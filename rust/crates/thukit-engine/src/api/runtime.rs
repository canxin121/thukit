//! Rust-owned application runtime for the Flutter boundary.
//!
//! Flutter supplies high-level inputs and receives stable status/data DTOs.
//! Cookies, identity handoff, second-factor requests, service tickets, CSRF
//! tokens, and live adapters stay inside this opaque Rust object.

use std::{
    collections::{HashMap, HashSet},
    fmt, fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use chrono::{
    DateTime, Datelike, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc,
};
#[cfg(feature = "ffi-bridge")]
use flutter_rust_bridge::frb;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use uuid::Uuid;

use super::{
    academic::CampusGradeReportDto,
    campus::{
        CampusOverviewFacade, CampusOverviewFacadeDto, CampusOverviewResolver, CampusScheduleDto,
        CampusSemesterScheduleDto,
    },
    service_catalog::ServiceCatalogDto,
};
use crate::{
    assessment_read::{
        AssessmentAdapter, AssessmentAdapterError, AssessmentAnswers, AssessmentBusinessProof,
        AssessmentEvaluation, AssessmentFormView, AssessmentPersonRole, AssessmentRef,
    },
    bank_read::{
        BankLedger, BankPaymentAdapter, BankPaymentBusinessProof, GraduateIncomeAdapter,
        GraduateIncomeBusinessProof, GraduateIncomeProfile,
    },
    cache::{JsonCacheEnvelope, JsonFileCache, read_untyped_json_envelope},
    campus_card_adapter::{
        CAMPUS_CARD_SSO_TARGET, CampusCardAdapterConfig, CampusCardClient, CampusCardSession,
    },
    campus_card_api::CampusCardWriteRequest,
    campus_card_read::{
        CampusCardAccountBinding, CampusCardTransactionQuery, CampusCardTransactionType,
    },
    campus_live::{CampusLiveConfig, CampusLiveDataSource, CampusTodoSource, campus_date_at},
    classroom_read::{
        CLASSROOM_ROAM_SELECTOR, ClassroomBuildingList, ClassroomReadAdapter, ClassroomSlotStatus,
    },
    domain::{CampusOverview, DateRange, ScheduleItem, TodoFilter},
    dorm_electricity_read::{
        DormElectricityAdapter, ElectricityBusinessProof, ElectricityPaymentHistory,
        ElectricityRemainder,
    },
    dorm_password_write::{
        DormPassword, DormPasswordWriteAdapter, DormPasswordWriteAdapterError,
        DormPasswordWriteOutcome,
    },
    identity::{
        FormEncoding, IdentityLoginProfile, LoginFormFields, LoginFormProfile, SecondAuthAction,
        SecondAuthActions, SecondAuthMethod, SecondAuthProfile,
    },
    identity_client::{
        IdentityClient, IdentityClientConfig, LoginFailureReason, LoginFormInput, PasswordInput,
    },
    identity_crypto::encrypt_password,
    identity_execution::IdentityExecutionClient,
    identity_session::{
        IdentitySessionError, IdentitySessionOrchestrator, IdentitySessionOutcome,
        IdentitySessionResult, TrustedDeviceOptions, TrustedDeviceStatus,
    },
    info_news::{
        NewsChannelOption, NewsDetail, NewsItem, NewsPage, NewsSearchInput, NewsSourceOption,
    },
    info_session::{InfoSessionAdapter, InfoSessionError, InfoWebVpnConfig},
    invoice_read::{
        INVOICE_WEBVPN_TARGET, InvoiceAdapter, InvoiceBusinessProof, InvoiceRef, MAX_INVOICE_PAGE,
    },
    learn_announcements::LearnAnnouncement,
    learn_client::{LearnClient, LearnClientConfig, LearnCourseRecord, LearnPageClassification},
    learn_todos::{LearnTodoConfig, LearnTodoSource},
    library_read::LibraryReadAdapter,
    library_room_read::{
        LibraryRoomAdapter, LibraryRoomBusinessProof, LibraryRoomCatalog, LibraryRoomRecord,
    },
    physical_exam_read::{PhysicalExamAdapter, PhysicalExamBusinessProof, PhysicalExamReport},
    program_read::{ProgramAdapter, ProgramBusinessProof, ProgramCompletion},
    protocol::{
        AcademicStage, CourseRole, SecondFactorMethod, ServiceId, ServiceSessionState, UserIdentity,
    },
    read::ReadPolicy,
    registrar::CalendarWindow,
    registrar_academic::{RegistrarGradesProfile, UndergraduateReportKind},
    registrar_client::registrar_exam::{
        RegistrarExamRecord, RegistrarExamSession, RegistrarExamWeekday,
    },
    registrar_client::{RegistrarClient, RegistrarClientConfig},
    reserves_read::{
        ReservesAdapter, ReservesBook, ReservesBookDetail, ReservesBusinessProof, ReservesRef,
    },
    services::{CampusDataSource, CampusOverviewRecoveryHints},
    session::{BoundCsrfToken, SessionCoordinator},
    sports_read::{
        SportsAdapter, SportsBusinessProof, SportsProfile, SportsReservationRecord, SportsResources,
    },
    tunet_client::{
        TunetClient, TunetClientConfig, TunetOnlineState, TunetStatusRecord, TunetStatusSignal,
    },
    usereg::{UseregDeviceTarget, UseregLoginCredentials, UseregProfile},
    usereg_adapter::{
        UseregAccountInfo, UseregAdapter, UseregAuthenticationState, UseregBalance,
        UseregCaptchaImage, UseregDevice, UseregValidationOutcome,
    },
    usereg_client::{UseregClient, UseregClientConfig},
    webvpn_identity::{WebVpnIdentityBootstrapper, WebVpnIdentityConfig},
};

const IDENTITY_BASE_URL: &str = "https://id.tsinghua.edu.cn/";
const IDENTITY_CALLBACK_PATH: &str = "/do/off/ui/auth/login/redirect2Jsp";
const IDENTITY_APP_ID: &str = "bb5df85216504820be7bba2b0ae1535b";
const LEARN_DIRECT_ORIGIN: &str = "https://learn.tsinghua.edu.cn/";
const LEARN_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc/";
const REGISTRAR_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421eaff4b8b69336153301c9aa596522b20bc86e6e559a9b290/";
/// The teaching-evaluation application's own campus host and mapping.
const ASSESSMENT_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421faef469069336153301c9aa596522b20e33c1eb39606919f/";
/// The e-invoice application's own campus host and mapping.  Its handoff is a
/// ticket exchange rather than a plain roam, so only the proved mapping root is
/// used to configure the read endpoints.
const INVOICE_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421f4ed519669247b59700f81b9991b2631aee63c51/";
/// The bank payroll host's WebVPN mapping.  Both payroll ledgers share it.
const BANK_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421e9ff459a69247b59700f81b9991b26317dbd36ae/";
/// The graduate-income host's WebVPN mapping.
const GRADUATE_INCOME_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421eaed4b9069377a517a1d88b89d1b37269c624d2b1c6925f37faea82b8d/";
const SPORTS_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421a5a70f8834396657761d88e29d51367b6a00/";
/// The course-reserve catalogue host's WebVPN mapping.  The hostname behind
/// this token is evidenced rather than inferred: a mapping token is the fixed
/// ASCII prefix followed by AES-128-CFB of the hostname under the same fixed
/// key and IV, and decoding this one yields `reserves.lib.tsinghua.edu.cn`.
const RESERVES_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421e2f2529935266d43300480aed641303c455d43259619a3eaf6eebb99/";
/// The CAB study-room application's own campus host and WebVPN mapping.  Like
/// the reserve catalogue above, the hostname behind this token is **evidenced**
/// rather than inferred: decoding the token yields `cab.lib.tsinghua.edu.cn`,
/// and the reference's own constants carry that hostname verbatim.
const LIBRARY_ROOM_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421f3f643d22b396a1e6a1b80a29f5d363409e413829737d1/";
/// Fixed Identity targets used by the reference's read-only recovery paths.
/// These are Identity login payloads, not INFO roaming selectors.
const RESERVES_IDENTITY_PAYLOAD: &str = crate::reserves_read::RESERVES_WEBVPN_TARGET;
const LIBRARY_BOOKING_IDENTITY_PAYLOAD: &str =
    "ef84f6d6784f6b834e5214f432d6173f/0?/api/id_tsinghua_callback";
const WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/";
const INFO_DIRECT_ORIGIN: &str = "https://info.tsinghua.edu.cn/";
// Current THUInfo public clients perform one target-application identity roam
// after the top-level WebVPN login before requesting WebVPN portal cookies.
// Keep this deployment id scoped to the portal bootstrap instead of treating
// it as the primary identity application's dynamic app id.
const PORTAL_ID_APP_ID: &str = "10000ea055dd8d81d09d5a1ba55d39ad";
const INFO_TARGET_PREFIX: &str =
    "/https/77726476706e69737468656265737421f9f9479369247b59700f81b9991b2631506205de/";
// Public THUInfo strings.ts read endpoints, scoped to their WebVPN mappings.
const LIBRARY_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421e3f24088693c6152301c9aa596522b204c02212b859d0a19/";
const ELECTRICITY_WEBVPN_BASE_URL: &str = "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421fdee49932a3526446d0187ab9040227bca90a6e14cc9/";
const USEREG_TARGET_PREFIX: &str =
    "/https/77726476706e69737468656265737421e5e4448e223726446d0187ab9040227b54b6c80fcd73/";
const CAMPUS_CARD_BASE_URL: &str = "https://card.tsinghua.edu.cn/";
const DEFAULT_CACHE_FILE: &str = "thudo-overview.json";
const DEFAULT_USER_AGENT: &str = "ThuKit/0.2.0-alpha.1";
const DEFAULT_DEVICE_NAME: &str = "thukit";
const DEVICE_FINGERPRINT_FILE: &str = ".thudo-device-fingerprint";

#[path = "terminal_device.rs"]
mod terminal_device;

#[path = "runtime_thos.rs"]
mod thos_runtime;

#[path = "runtime_login_services.rs"]
mod login_services;
#[path = "runtime_schedule_editor.rs"]
mod schedule_editor;
#[path = "runtime_usereg_session.rs"]
mod usereg_session;

#[path = "runtime_learn_discussions.rs"]
mod learn_discussions_runtime;
#[path = "runtime_learn_file_download.rs"]
mod learn_file_download_runtime;
#[path = "runtime_learn_files.rs"]
mod learn_files_runtime;

#[path = "runtime_learn_calendar.rs"]
mod learn_calendar_runtime;

#[path = "runtime_school_calendar.rs"]
mod school_calendar_runtime;

#[path = "runtime_learn_homework.rs"]
mod learn_homework_runtime;

#[path = "runtime_news_write.rs"]
mod news_write_runtime;

#[path = "runtime_library_write.rs"]
mod library_write_runtime;

#[path = "runtime_identity_app_auth.rs"]
mod identity_app_auth;

#[path = "runtime_campus_card_write.rs"]
mod campus_card_write_runtime;

#[path = "runtime_dorm_password_write.rs"]
mod dorm_password_write_runtime;

#[path = "runtime_sports_write.rs"]
mod sports_write_runtime;

#[cfg_attr(feature = "ffi-bridge", frb(ignore))]
mod electricity_auth {
    include!("runtime_electricity_auth.rs");
}

#[path = "runtime_registrar_auth.rs"]
mod registrar_auth;

#[path = "runtime_graduate_exams.rs"]
mod graduate_exams;

#[path = "runtime_card_auth.rs"]
mod card_auth;

#[path = "runtime_validation_scope.rs"]
mod validation_scope;
use validation_scope::{LearnValidationEvidence, ValidationWorkspace};

// Internal recovery types opt out of bridge generation in their definitions.
// Do not put a procedural attribute on this out-of-line module on stable Rust.
#[path = "runtime_lifecycle.rs"]
mod lifecycle;
use lifecycle::RecoveryLifecycle;

#[path = "runtime_reference_recovery.rs"]
mod reference_recovery;

#[cfg(feature = "terminal-check")]
#[path = "cli_validation.rs"]
pub mod cli_validation;
/// The bridge uses this value to request a live semester lookup after Learn
/// authentication. It is a mode, never a guessed production semester ID.
pub(crate) const AUTO_SEMESTER: &str = "auto";

/// Stable runtime state for Flutter.  It contains no protocol URLs, cookies,
/// raw HTML, ticket values, or error backtraces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusRuntimeStatusDto {
    pub state: String,
    pub username: Option<String>,
    pub second_factor_methods: Vec<String>,
    pub masked_phone: Option<String>,
    pub overview_available: bool,
    pub trusted_device_status: Option<String>,
    /// Indicates only that this account has an explicitly saved private-vault
    /// credential available for one bounded recovery attempt. It never
    /// contains the credential, Cookie, ticket, or private vault record.
    pub automatic_recovery_enabled: bool,
    pub error: Option<String>,
}

/// Process-local authority for disconnecting the portal connection that this
/// runtime just established and verified. It is deliberately separate from
/// `SessionCoordinator`: a TUNet login does not create an Auth account or a
/// resumable service session.
struct TunetConnectionTarget {
    client: TunetClient,
    username: String,
    local_ipv4: String,
}

/// Redacted local account evidence for existing App pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusAccountSessionDto {
    pub state: String,
    pub username: Option<String>,
    pub requires_identity: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusAccountSessionsDto {
    pub identity: CampusRuntimeStatusDto,
    pub self_service: CampusAccountSessionDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ServiceSecondFactorTarget {
    Portal,
    CampusCard,
    Electricity,
    Reserves,
    LibraryBooking,
    LibraryRoom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingServiceSecondFactor {
    target: ServiceSecondFactorTarget,
    challenge: crate::protocol::SecondFactorChallenge,
}

fn service_second_factor_retry_target(
    pending: ServiceSecondFactorTarget,
) -> ServiceSecondFactorTarget {
    pending
}

fn portal_second_factor_requires_batch_pause(
    portal_result: &Result<(), String>,
    pending: Option<&PendingServiceSecondFactor>,
) -> bool {
    portal_result.is_err()
        && pending.is_some_and(|pending| pending.target == ServiceSecondFactorTarget::Portal)
}

fn record_portal_dependent_cases_blocked(
    ledger: &mut crate::live_validation::LiveValidationLedger,
) {
    for name in [
        "learn_courses",
        "learn_calendar",
        "learn_todos",
        "learn_files",
        "learn_file_download",
        "learn_discussions",
        "learn_homework",
        "learn_homework_detail",
        "thos_pending",
        "thos_completed",
        "thos_drafts",
        "thos_unread",
        "thos_phases",
        "info_news",
        "registrar_schedule",
        "registrar_grades",
        "registrar_exams",
        "library_area_tree",
        "classroom_buildings",
        "electricity_remainder",
        "overview_live_inputs",
    ] {
        ledger.record(
            name,
            Err(String::from("portal prerequisite became unavailable")),
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeReadPolicy {
    CacheOnly,
    PreferFreshCache,
    Refresh,
}

impl From<RuntimeReadPolicy> for ReadPolicy {
    fn from(value: RuntimeReadPolicy) -> Self {
        match value {
            RuntimeReadPolicy::CacheOnly => Self::CacheOnly,
            RuntimeReadPolicy::PreferFreshCache => Self::PreferFreshCache,
            RuntimeReadPolicy::Refresh => Self::Refresh,
        }
    }
}

impl TryFrom<ReadPolicy> for RuntimeReadPolicy {
    type Error = &'static str;

    fn try_from(value: ReadPolicy) -> Result<Self, Self::Error> {
        match value {
            ReadPolicy::CacheOnly => Ok(Self::CacheOnly),
            ReadPolicy::PreferFreshCache => Ok(Self::PreferFreshCache),
            ReadPolicy::Refresh => Ok(Self::Refresh),
            _ => Err("unsupported ReadPolicy for RuntimeReadPolicy"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendSecondFactorPlan {
    SubmitWechat(String),
    Unused,
    MissingCode,
    Unsupported,
}

pub fn backend_validation_second_factor_plan(
    methods: &[String],
    code: Option<String>,
) -> BackendSecondFactorPlan {
    let code = code.filter(|code| !code.is_empty() && code.len() <= 64);
    if methods.iter().any(|method| method == "wechat") {
        code.map(BackendSecondFactorPlan::SubmitWechat)
            .unwrap_or(BackendSecondFactorPlan::MissingCode)
    } else if methods.is_empty() {
        BackendSecondFactorPlan::Unused
    } else {
        BackendSecondFactorPlan::Unsupported
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendWechatSecondFactorAction {
    Submit(String),
    SendOnceThenPrompt,
    MissingCode,
    Unused,
    Unsupported,
}

pub fn backend_validation_wechat_action(
    methods: &[String],
    code: Option<String>,
    explicit_send_enabled: bool,
) -> BackendWechatSecondFactorAction {
    if !methods.iter().any(|method| method == "wechat") {
        return if methods.is_empty() {
            BackendWechatSecondFactorAction::Unused
        } else {
            BackendWechatSecondFactorAction::Unsupported
        };
    }
    match code.filter(|code| !code.is_empty() && code.len() <= 64) {
        Some(code) => BackendWechatSecondFactorAction::Submit(code),
        None if explicit_send_enabled => BackendWechatSecondFactorAction::SendOnceThenPrompt,
        None => BackendWechatSecondFactorAction::MissingCode,
    }
}

fn learn_failure_code(error: &crate::learn_client::LearnClientError) -> &'static str {
    use crate::learn_client::LearnClientError as Error;
    match error {
        Error::UnexpectedOrigin => "learn_response_origin",
        Error::UnexpectedPath => "learn_response_path",
        Error::UnexpectedQuery => "learn_response_query",
        Error::SessionExpired => "learn_auth_required",
        Error::Transport(_) => "learn_transport",
        Error::Csrf(_) => "learn_csrf_invalid",
        _ => "learn_response_format",
    }
}

/// Arranges one questionnaire's display copy for the bridge.
///
/// The engine view is the value the SDK layer returns, so the runtime converts
/// it rather than rebuilding it: the copy is display values only, and the
/// submission state stays with the runtime-resident form, so nothing here can
/// be posted back.
fn form_view_dto(view: &AssessmentFormView, field_count: usize) -> AssessmentFormViewDto {
    AssessmentFormViewDto {
        course: view.course().to_owned(),
        reference: view.reference(),
        score: view.score(),
        comment: view.suggestion().map(str::to_owned),
        comment_editable: view.suggestion().is_some(),
        teachers: view.teachers().iter().map(person_dto).collect(),
        assistants: view.assistants().iter().map(person_dto).collect(),
        field_count,
    }
}

/// Rebuilds the engine view from a bridge DTO so both layers describe the same
/// questionnaire with the same type.
pub(crate) fn form_view_from_dto(dto: AssessmentFormViewDto) -> AssessmentFormView {
    AssessmentFormView::from_parts(
        dto.reference,
        dto.course,
        dto.score,
        dto.comment,
        dto.teachers.into_iter().map(person_view_from_dto).collect(),
        dto.assistants
            .into_iter()
            .map(person_view_from_dto)
            .collect(),
        usize::try_from(dto.field_count).unwrap_or(usize::MAX),
    )
}

fn person_view_from_dto(dto: AssessmentPersonDto) -> crate::assessment_read::AssessmentPersonView {
    crate::assessment_read::AssessmentPersonView::from_parts(
        dto.name,
        if dto.assistant {
            AssessmentPersonRole::Assistant
        } else {
            AssessmentPersonRole::Teacher
        },
        dto.questions
            .into_iter()
            .map(|question| {
                crate::assessment_read::AssessmentQuestionView::from_parts(
                    question.text,
                    question.score,
                    question.comment,
                )
            })
            .collect(),
    )
}

fn person_dto(person: &crate::assessment_read::AssessmentPersonView) -> AssessmentPersonDto {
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

fn info_failure_code(error: &InfoSessionError) -> &'static str {
    match error {
        InfoSessionError::NewsHttpStatus { .. } => "info_news_http",
        InfoSessionError::NewsNavigationCycle => "info_news_redirect_cycle",
        InfoSessionError::NewsNavigationLimit => "info_news_redirect_limit",
        InfoSessionError::UnexpectedOrigin | InfoSessionError::NewsUnexpectedOrigin => {
            "info_origin_rejected"
        }
        InfoSessionError::HandoffUnexpectedPath | InfoSessionError::NewsUnexpectedPath => {
            "info_mapping_rejected"
        }
        InfoSessionError::LoginRequired => "info_session_expired",
        InfoSessionError::MissingCookieCsrf => "info_csrf_missing",
        InfoSessionError::Profile(crate::info::InfoError::ResultFailureWithTarget) => {
            "info_handoff_result_with_target"
        }
        InfoSessionError::Profile(crate::info::InfoError::ResultFailureWithObject) => {
            "info_handoff_result_with_object"
        }
        InfoSessionError::Profile(crate::info::InfoError::ResultFailureWithObjectNoTarget) => {
            "info_handoff_result_object_no_target"
        }
        InfoSessionError::Profile(crate::info::InfoError::ResultFailureWithMessage) => {
            "info_handoff_result_with_message"
        }
        InfoSessionError::Profile(crate::info::InfoError::ResultFailure) => {
            "info_handoff_result_failure"
        }
        InfoSessionError::Profile(crate::info::InfoError::SuccessFlagFailure) => {
            "info_handoff_success_flag_failure"
        }
        InfoSessionError::Profile(crate::info::InfoError::ErrorFieldFailure) => {
            "info_handoff_error_field_failure"
        }
        InfoSessionError::Profile(crate::info::InfoError::MessageFailure) => {
            "info_handoff_message_failure"
        }
        InfoSessionError::Profile(crate::info::InfoError::BusinessFailure) => {
            "info_handoff_rejected"
        }
        InfoSessionError::Profile(crate::info::InfoError::LoginRequired) => "info_session_expired",
        InfoSessionError::Profile(_) => "info_handoff_envelope",
        InfoSessionError::Client(error) => info_client_failure_code(error),
        InfoSessionError::Transport(_) => "info_transport",
        InfoSessionError::SessionProofMissing => "info_handoff_proof_missing",
        InfoSessionError::HandoffStatus { .. } => "info_handoff_http",
        InfoSessionError::News(crate::info_news::NewsParseError::DetailMalformedPayload {
            field,
            reason,
        }) => match field.as_str() {
            "object" | "object.xxDto" => "info_detail_envelope",
            "bt" | "object.xxDto.bt" => "info_detail_title",
            "nr" | "object.xxDto.nr" => "info_detail_content",
            "object.xxDto.xxid" => "info_detail_id",
            "document" => "info_detail_encoding",
            "legacy.policy" => "info_detail_legacy_policy",
            "legacy.html" => "info_detail_legacy_html",
            "legacy.title" => "info_detail_legacy_title",
            "legacy.fragment" if reason == "HTML tag is not terminated" => {
                "info_detail_legacy_tag_unterminated"
            }
            "legacy.fragment" => "info_detail_legacy_fragment",
            "legacy.validation" => "info_detail_legacy_control",
            "legacy.summary" if reason == "unterminated HTML markup" => {
                "info_detail_legacy_summary_markup"
            }
            "legacy.summary"
                if matches!(
                    reason.as_str(),
                    "invalid hexadecimal HTML entity"
                        | "invalid decimal HTML entity"
                        | "invalid HTML entity code point"
                ) =>
            {
                "info_detail_legacy_entity"
            }
            "legacy.summary" => "info_detail_legacy_summary",
            "legacy.content" if reason == "reference body selector has no match" => {
                "info_detail_legacy_selector_missing"
            }
            "legacy.content" if reason == "reference-selected article body is empty" => {
                "info_detail_legacy_empty"
            }
            "legacy.content" => "info_detail_legacy_content",
            _ => "info_detail_field",
        },
        InfoSessionError::News(crate::info_news::NewsParseError::CatalogMalformedPayload {
            ..
        }) => "info_catalog_format",
        InfoSessionError::News(_) => "info_detail_parse",
        _ => "info_service_unconfirmed",
    }
}

fn info_client_failure_code(error: &crate::info_client::InfoClientError) -> &'static str {
    use crate::info_client::InfoClientError as ClientError;

    match error {
        ClientError::UnexpectedOrigin => "info_origin_rejected",
        ClientError::UnexpectedPath => "info_mapping_rejected",
        ClientError::HttpStatus { .. } => "info_handoff_http",
        ClientError::Transport(_) => "info_transport",
        ClientError::Profile(crate::info::InfoError::ResultFailureWithTarget) => {
            "info_handoff_result_with_target"
        }
        ClientError::Profile(crate::info::InfoError::ResultFailureWithObject) => {
            "info_handoff_result_with_object"
        }
        ClientError::Profile(crate::info::InfoError::ResultFailureWithObjectNoTarget) => {
            "info_handoff_result_object_no_target"
        }
        ClientError::Profile(crate::info::InfoError::ResultFailureWithMessage) => {
            "info_handoff_result_with_message"
        }
        ClientError::Profile(crate::info::InfoError::ResultFailure) => {
            "info_handoff_result_failure"
        }
        ClientError::Profile(crate::info::InfoError::SuccessFlagFailure) => {
            "info_handoff_success_flag_failure"
        }
        ClientError::Profile(crate::info::InfoError::ErrorFieldFailure) => {
            "info_handoff_error_field_failure"
        }
        ClientError::Profile(crate::info::InfoError::MessageFailure) => {
            "info_handoff_message_failure"
        }
        ClientError::Profile(crate::info::InfoError::BusinessFailure) => "info_handoff_rejected",
        ClientError::Profile(crate::info::InfoError::LoginRequired) => "info_session_expired",
        ClientError::Profile(_) => "info_handoff_envelope",
        ClientError::HtmlPage {
            classification: crate::info_client::InfoHtmlClassification::LoginRequired,
            ..
        } => "info_session_expired",
        _ => "info_handoff_client",
    }
}

fn trace_session_reuse(service: &'static str, result: &'static str) {
    tracing::info!(target:"thukit::auth",event="session_reuse_decision",service,reuse_result=result);
}
fn portal_probe_requires_login(reason: &str) -> bool {
    matches!(
        reason,
        "portal_resume_csrf_missing"
            | "portal_resume_login_required"
            | "portal_resource_login_required"
            | "portal_resource_http_rejected"
            | "portal_resource_webvpn_login"
            | "portal_resource_identity_login"
            | "portal_resource_document_login"
            | "portal_identity_entry_password_form"
            | "portal_resume_password_required"
    )
}

fn portal_reason_requires_interactive_auth(reason: &str) -> bool {
    matches!(
        reason,
        "portal_resume_password_required"
            | "portal_resume_trusted_password_form"
            | "portal_identity_entry_password_form"
            | "portal_identity_target_password_form"
    )
}

/// A trusted-device/SSO continuation may fail after the first probe has
/// already classified the resource as an authentication boundary.  Only a
/// current response that explicitly presents a password boundary (or rejects
/// the trusted continuation with an authentication status) may keep the
/// private-vault fallback open.  Network, rate-limit, routing, parser, 2FA,
/// and otherwise unconfirmed outcomes must close it again.
fn portal_recovery_error_allows_private_credential(reason: &str) -> bool {
    portal_reason_requires_interactive_auth(reason) || reason == "portal_resume_sso_rejected"
}

fn card_probe_allows_initial_handoff(reason: &str) -> bool {
    // Do not apply this recovery policy to card account/transaction failures,
    // malformed payloads, unknown encrypted failures, network/HTTP outages,
    // or a session resolving to a different user.
    matches!(
        reason,
        "campus_card_cookie_rejected" | "campus_card_probe_outer_failure"
    )
}

fn card_probe_reason(error: &crate::campus_card_adapter::CampusCardAdapterError) -> &'static str {
    use crate::campus_card_adapter::CampusCardAdapterError as Error;
    match error {
        Error::Transport => "campus_card_probe_network",
        Error::HttpStatus { status: 429 } => "campus_card_rate_limited",
        Error::HttpStatus { status: 503 } => "campus_card_probe_unavailable",
        Error::HttpStatus { .. } => "campus_card_probe_http",
        Error::SessionExpired => "campus_card_cookie_rejected",
        Error::AccountMismatch => "campus_card_account_mismatch",
        Error::InvalidSessionResponse => "campus_card_probe_account_missing",
        Error::InvalidEncryptedPayload => "campus_card_encrypted_payload_format",
        Error::EncryptedServiceFailure => "campus_card_service_rejected",
        // A write refusal can only reach this probe mapper if a probe was ever
        // dispatched as a write, which it is not; it is mapped rather than
        // folded into the catch-all so a future probe path cannot silently
        // report a rejected state change as a malformed response.
        Error::Refused => "campus_card_service_rejected",
        Error::UnexpectedOrigin | Error::UnexpectedPath | Error::UnexpectedRedirect => {
            "campus_card_probe_route"
        }
        Error::InvalidConfig => "campus_card_probe_config",
        Error::Parse(crate::campus_card_read::CampusCardParseError::MalformedJson) => {
            "campus_card_probe_invalid_json"
        }
        Error::Parse(crate::campus_card_read::CampusCardParseError::MalformedEnvelope) => {
            "campus_card_probe_invalid_envelope"
        }
        Error::Parse(crate::campus_card_read::CampusCardParseError::MissingResultData) => {
            "campus_card_probe_result_missing"
        }
        Error::Parse(crate::campus_card_read::CampusCardParseError::OuterFailure) => {
            "campus_card_probe_outer_failure"
        }
        Error::UnexpectedResponse | Error::Parse(_) => "campus_card_probe_format",
    }
}

fn portal_roam_login_input<'a>(
    username: &'a str,
    wire_password: &'a str,
    fingerprint: &'a str,
) -> LoginFormInput<'a> {
    LoginFormInput::new(username, PasswordInput::precomputed_wire(wire_password))
        .with_fingerprint(fingerprint)
        .with_generated_fingerprint("")
        .with_captcha("")
}

fn portal_target_from_identity_evidence(
    client: &IdentityClient,
    final_url: &Url,
    status: reqwest::StatusCode,
    redirect_location: Option<&Url>,
    body: &str,
) -> Option<Url> {
    let info_origin = Url::parse(INFO_DIRECT_ORIGIN).ok()?;
    if (status.is_success() || status.is_redirection())
        && let Some(location) = redirect_location
        && portal_identity_target_allowed(location, &info_origin)
    {
        return Some(location.clone());
    }
    if !status.is_success() {
        return None;
    }
    let page = client.parse_login_page(body);
    if page.failure.is_some() || page.has_login_form || page.second_factor_marker.is_some() {
        return None;
    }
    client
        .first_static_redirect_url_for_origin(final_url, body, &info_origin)
        .or_else(|| {
            let oauth_origin = WebVpnIdentityConfig::current().oauth_origin().clone();
            client
                .first_static_redirect_url_for_origin(final_url, body, &oauth_origin)
                .filter(|url| portal_server_selected_oauth_target_allowed(url, &info_origin))
        })
}

fn portal_fresh_entry_has_terminal_failure(client: &IdentityClient, body: &str) -> bool {
    let page = client.parse_login_page(body);
    page.failure
        .as_ref()
        .is_some_and(|failure| failure.reason != LoginFailureReason::Generic)
}

fn portal_target_from_submitted_identity_evidence(
    client: &IdentityClient,
    final_url: &Url,
    status: reqwest::StatusCode,
    redirect_location: Option<&Url>,
    body: &str,
) -> Option<Url> {
    if let Some(target) =
        portal_target_from_identity_evidence(client, final_url, status, redirect_location, body)
    {
        return Some(target);
    }
    if !status.is_success() || !client.has_identity_success_marker(body) {
        return None;
    }
    let page = client.parse_login_page(body);
    if page.second_factor_marker.is_some()
        || page
            .failure
            .as_ref()
            .is_some_and(|failure| failure.reason != LoginFailureReason::Generic)
    {
        return None;
    }
    let info_origin = Url::parse(INFO_DIRECT_ORIGIN).ok()?;
    client
        .first_static_redirect_url_for_origin(final_url, body, &info_origin)
        .or_else(|| {
            let oauth_origin = WebVpnIdentityConfig::current().oauth_origin().clone();
            client
                .first_static_redirect_url_for_origin(final_url, body, &oauth_origin)
                .filter(|url| portal_server_selected_oauth_target_allowed(url, &info_origin))
        })
}

fn card_target_from_identity_evidence(
    client: &IdentityClient,
    final_url: &Url,
    status: reqwest::StatusCode,
    redirect_location: Option<&Url>,
    body: &str,
    card_origin: &Url,
) -> Option<Url> {
    if (status.is_success() || status.is_redirection())
        && let Some(location) = redirect_location
        && same_origin(location, card_origin)
        && location.username().is_empty()
        && location.password().is_none()
        && location.fragment().is_none()
    {
        return Some(location.clone());
    }
    if !status.is_success() {
        return None;
    }
    let page = client.parse_login_page(body);
    if page.failure.is_some() || page.has_login_form || page.second_factor_marker.is_some() {
        return None;
    }
    client.first_static_redirect_url_for_origin(final_url, body, card_origin)
}

fn completed_service_second_factor_handoff(
    target: ServiceSecondFactorTarget,
    client: &IdentityClient,
    response: &crate::identity_execution::IdentityHttpResponse,
    card_origin: &Url,
) -> Option<Url> {
    match target {
        ServiceSecondFactorTarget::Portal => portal_target_from_submitted_identity_evidence(
            client,
            &response.final_url,
            response.status,
            response.redirect_location.as_ref(),
            response.body(),
        ),
        ServiceSecondFactorTarget::Electricity => electricity_auth::selected_target(
            client,
            response,
            &electricity_auth::ElectricityFlow::current(),
        ),
        ServiceSecondFactorTarget::CampusCard => card_target_from_identity_evidence(
            client,
            &response.final_url,
            response.status,
            response.redirect_location.as_ref(),
            response.body(),
            card_origin,
        ),
        ServiceSecondFactorTarget::Reserves
        | ServiceSecondFactorTarget::LibraryBooking
        | ServiceSecondFactorTarget::LibraryRoom => identity_app_auth::selected_handoff(
            client,
            response,
            identity_app_auth::mapping_base(target)?,
            &WebVpnIdentityConfig::current(),
        ),
    }
}

fn portal_oauth_redirect_url(target: &Url) -> Result<Url, String> {
    let info_origin =
        Url::parse(INFO_DIRECT_ORIGIN).map_err(|_| String::from("WebVPN 门户目标配置无效"))?;
    if portal_server_selected_oauth_target_allowed(target, &info_origin) {
        return Ok(target.clone());
    }
    if !same_origin(target, &info_origin)
        || !target.username().is_empty()
        || target.password().is_some()
        || target.fragment().is_some()
    {
        return Err(String::from("WebVPN 门户目标跳转被拒绝，请稍后重试"));
    }
    crate::portal_resume::broker_target(&WebVpnIdentityConfig::current(), target.clone())
        .map_err(|_| String::from("WebVPN 门户目标跳转被拒绝，请稍后重试"))
}

fn portal_identity_target_allowed(target: &Url, info_origin: &Url) -> bool {
    (same_origin(target, info_origin)
        && target.username().is_empty()
        && target.password().is_none()
        && target.fragment().is_none())
        || portal_server_selected_oauth_target_allowed(target, info_origin)
}

/// The current public reference client preserves an OAuth broker URL when the
/// identity success page already selected it, instead of wrapping that URL in
/// another `/lb-auth/lbredirect` request. Validate the fixed INFO authority
/// separately from the reference's raw URI tail; inner query parameters must
/// not replace broker authority fields or escape to another target origin.
fn validated_server_selected_portal_oauth(target: &Url, info_origin: &Url) -> bool {
    crate::portal_resume::validated_info_broker(
        target,
        &WebVpnIdentityConfig::current(),
        info_origin,
    )
}

fn portal_webvpn_target_allowed(url: &Url) -> bool {
    let Ok(webvpn) = Url::parse(WEBVPN_BASE_URL) else {
        return false;
    };
    same_origin(&webvpn, url)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && (matches!(url.path(), "/" | "/login")
            || url.path().starts_with("/https/")
            || url.path().starts_with("/http/")
            || url.path().starts_with("/http-"))
}

fn portal_info_target_allowed(url: &Url) -> bool {
    let Ok(info) = Url::parse(INFO_DIRECT_ORIGIN) else {
        return false;
    };
    same_origin(url, &info)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.path().starts_with("/f/info/gxfw_fg/")
}

fn portal_identity_handoff_target_allowed(url: &Url) -> bool {
    let Ok(identity) = Url::parse(IDENTITY_BASE_URL) else {
        return false;
    };
    let path = url.path().trim_end_matches('/');
    same_origin(url, &identity)
        && (matches!(
            path,
            IDENTITY_CALLBACK_PATH
                | "/do/off/ui/auth/login/check"
                | "/do/off/ui/auth/login/checkSingle"
        ) || path.starts_with("/do/off/ui/auth/login/form/"))
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

fn portal_oauth_bridge_target_allowed(url: &Url) -> bool {
    let oauth = WebVpnIdentityConfig::current().oauth_origin().clone();
    same_origin(url, &oauth)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && (url.path() == "/lb-auth/lbredirect" || url.path().starts_with("/thu-oauth/"))
}

fn portal_server_selected_oauth_target_allowed(target: &Url, info_origin: &Url) -> bool {
    validated_server_selected_portal_oauth(target, info_origin)
        || (portal_oauth_bridge_target_allowed(target) && target.path().starts_with("/thu-oauth/"))
}

fn portal_handoff_redirect_allowed(from: &Url, to: &Url) -> bool {
    let webvpn = Url::parse(WEBVPN_BASE_URL).ok();
    let oauth = WebVpnIdentityConfig::current().oauth_origin().clone();
    let from_known_origin = webvpn
        .as_ref()
        .is_some_and(|origin| same_origin(from, origin))
        || same_origin(from, &oauth)
        || portal_identity_handoff_target_allowed(from);
    from_known_origin
        && (portal_webvpn_target_allowed(to)
            || portal_oauth_bridge_target_allowed(to)
            || portal_info_target_allowed(to)
            || portal_identity_handoff_target_allowed(to))
}

fn portal_redirect_rejection_category(url: &Url) -> &'static str {
    let Ok(webvpn) = Url::parse(WEBVPN_BASE_URL) else {
        return "unknown_origin";
    };
    let oauth = WebVpnIdentityConfig::current().oauth_origin().clone();
    let Ok(info) = Url::parse(INFO_DIRECT_ORIGIN) else {
        return "unknown_origin";
    };
    if same_origin(url, &info) {
        "info_route"
    } else if same_origin(url, &webvpn) {
        "webvpn_route"
    } else if same_origin(url, &oauth) {
        "oauth_route"
    } else if let Ok(identity) = Url::parse(IDENTITY_BASE_URL)
        && same_origin(url, &identity)
    {
        let path = url.path().trim_end_matches('/');
        match path {
            IDENTITY_CALLBACK_PATH => "identity_callback_route",
            "/do/off/ui/auth/login/check" => "identity_submit_route",
            "/do/off/ui/auth/login/checkSingle" => "identity_check_single_route",
            path if path.starts_with("/do/off/ui/auth/login/form/") => "identity_login_form_route",
            _ => "identity_other_route",
        }
    } else if url.host_str() == Some("info.tsinghua.edu.cn") {
        "info_origin_variant"
    } else if url.host_str() == Some("webvpn.tsinghua.edu.cn") {
        "webvpn_origin_variant"
    } else if url.host_str() == Some("oauth.tsinghua.edu.cn") {
        "oauth_origin_variant"
    } else if url.host_str() == Some("id.tsinghua.edu.cn") {
        "identity_origin"
    } else if url.host_str() == Some("card.tsinghua.edu.cn") {
        "card_origin"
    } else if url
        .host_str()
        .is_some_and(|host| host.ends_with(".tsinghua.edu.cn"))
    {
        "other_campus_origin"
    } else {
        "foreign_origin"
    }
}

fn debug_portal_handoff(
    stage: &str,
    status: Option<reqwest::StatusCode>,
    url: &Url,
    location: Option<&Url>,
) {
    let location_category = location
        .map(portal_redirect_rejection_category)
        .unwrap_or("missing");
    let phase = match stage {
        "selected-target" => "selected_target",
        _ => "other",
    };
    tracing::debug!(target:"thukit::auth",event="portal_handoff",phase,http_status=status.map_or(0,|s|s.as_u16()),endpoint=crate::telemetry::endpoint(url),reason=location_category);
}

fn portal_handoff_target_allowed(url: &Url) -> bool {
    (portal_webvpn_target_allowed(url) && url.path().starts_with(INFO_TARGET_PREFIX))
        || portal_info_target_allowed(url)
}

fn portal_resume_handoff_error_message(reason: &'static str) -> &'static str {
    match reason {
        "portal_resume_second_factor_required" => "WebVPN 门户需要二次认证，请在登录页完成验证",
        "portal_resume_sso_network"
        | "portal_resume_trusted_network"
        | "portal_resume_rate_limited" => "WebVPN 门户网络连接失败，请稍后重试",
        "portal_resume_trusted_unconfirmed" => "WebVPN 门户免密码续接未确认，已保留其他会话",
        "portal_resume_trusted_password_form"
        | "portal_resume_password_required"
        | "portal_resume_identity_rejected"
        | "portal_resume_captcha_required"
        | "portal_resume_credential_page_rejected"
        | "portal_resume_identity_failure"
        | "portal_resume_sso_rejected" => "WebVPN 门户需要交互认证，已保留其他会话",
        "portal_resume_sso_route" => "WebVPN 门户目标跳转被拒绝，请稍后重试",
        "portal_resume_config" => "WebVPN 门户配置无效",
        _ => "WebVPN 门户目标页状态未确认，请稍后重试",
    }
}

/// Captcha bytes are returned only to the explicit USEREG login dialog.  The
/// custom debug implementation reports metadata rather than dumping an image
/// into logs or error diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub struct UseregCaptchaDto {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Display-only continuation of an explicit App login. Credentials and the
/// pending captcha submission remain in this same Rust runtime.
#[derive(Clone)]
pub struct CampusLoginContinuationDto {
    pub usereg_username: Option<String>,
    pub usereg_captcha: Option<UseregCaptchaDto>,
    pub issues: Vec<String>,
}

impl fmt::Debug for UseregCaptchaDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UseregCaptchaDto")
            .field("content_type", &self.content_type)
            .field("byte_len", &self.bytes.len())
            .finish()
    }
}

/// Safe, bridge-ready representation of one INFO portal news item.  The
/// article link is the normalized portal path returned by INFO; session
/// cookies and CSRF values remain in the Rust adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoNewsItemDto {
    pub id: String,
    pub title: String,
    pub link: String,
    pub published_at: String,
    pub source: String,
    pub topped: bool,
    pub channel: String,
    pub favorited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoNewsPageDto {
    pub feed: String,
    pub items: Vec<InfoNewsItemDto>,
    pub empty: bool,
    /// Optional for compatibility with deterministic legacy gateways. The
    /// production Rust runtime always fills all provenance fields so Flutter
    /// can distinguish live data from a verified durable cache.
    pub generated_at: Option<String>,
    pub source: Option<String>,
    pub status: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoNewsAttachmentDto {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoNewsDetailDto {
    pub id: String,
    pub title: String,
    pub content_html: String,
    pub summary: String,
    pub attachments: Vec<InfoNewsAttachmentDto>,
}

/// Source-aware INFO detail.  The legacy `InfoNewsDetailDto` remains available
/// for small deterministic gateways; production Flutter code can use this
/// envelope to distinguish a live article from a verified fresh or stale
/// cache without looking at Rust session state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoNewsDetailResultDto {
    pub id: String,
    pub title: String,
    pub content_html: String,
    pub summary: String,
    pub attachments: Vec<InfoNewsAttachmentDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoNewsFilterDto {
    pub id: String,
    pub label: String,
}

/// Source-owned INFO filter catalogs. If the retired channel route returns a
/// proven 404, live source options remain usable with an explicit partial
/// status and channel error; no channel options are invented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoNewsCatalogDto {
    pub sources: Vec<InfoNewsFilterDto>,
    pub channels: Vec<InfoNewsFilterDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub channel_error: Option<String>,
}

/// One server-owned INFO subscription rule. The upstream rule ID stays in
/// Rust; this read-only view cannot be used to remove or mutate a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoNewsSubscriptionDto {
    /// Per-runtime opaque selector; the server rule ID never crosses FRB.
    pub selector: String,
    pub title: String,
    pub order: i64,
    pub sources: Vec<String>,
    pub channels: Vec<String>,
    pub keyword: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoNewsSubscriptionsDto {
    pub rules: Vec<InfoNewsSubscriptionDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoNewsFavoritesDto {
    pub items: Vec<InfoNewsItemDto>,
    pub empty: bool,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// Source-aware library area directory. Area metadata is safe to cache; seat
/// inventory and socket state are deliberately not included here.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryAreaTreeResultDto {
    pub areas: Vec<crate::library_read::LibraryAreaDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware opening-window directory for one server-provided section.
/// The section id is echoed so a caller cannot accidentally apply a cached
/// schedule to another area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDaySegmentsResultDto {
    pub section_id: u64,
    pub segments: Vec<crate::library_read::LibraryDaySegmentDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Live seats with optional socket annotations from the same section.
/// Socket failure is reported separately and cannot discard a successful
/// inventory read or masquerade as proof that the section has no sockets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySeatBrowseResultDto {
    pub seats: Vec<crate::library_read::LibrarySeatWithSocketDto>,
    pub socket_error: Option<String>,
}

/// One seat of a section's live inventory, reduced to the two facts a booking
/// is decided on.
///
/// It is produced only by this Runtime's own seat read, so a booking can never
/// name a seat the service did not return, and the category can never be chosen
/// by a caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ConfirmedLibrarySeat {
    is_available: bool,
    area_type: i64,
}

/// One free slot of a venue's live slot list, reduced to the facts a booking is
/// built from.
///
/// It is produced only by this Runtime's own slot read, so the venue's own
/// booking hash, the venue and item identifiers, and the date a booking carries
/// are never a caller's.  A caller names a slot by the opaque selector this
/// Runtime minted for that read, and everything else the order body needs comes
/// from here.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfirmedSportsSlot {
    /// The slot's booking hash, valid for one order.
    res_hash: String,
    /// The venue's own cost token, verbatim as the read reported it.
    cost: Option<String>,
    gym_id: String,
    item_id: String,
    date: String,
}

/// The account's own reservation list.
///
/// A row carries a selector only when the service's row also carried a
/// cancellation control; `selector: None` is the service's own statement that
/// this reservation can no longer be cancelled, and is deliberately distinct
/// from a row that is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryReservationsDto {
    pub reservations: Vec<LibraryReservationDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// One reservation row.  The selector is a per-Runtime opaque handle and the
/// service's own cancellation identifier is never part of this DTO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryReservationDto {
    pub selector: Option<String>,
    pub position: String,
    pub time: String,
    pub status: String,
}

/// Source-aware classroom directory.  The weekly availability matrix remains
/// live-only; this envelope is limited to the slowly changing building
/// selectors and their server-provided default week numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassroomBuildingsResultDto {
    pub buildings: Vec<ClassroomBuildingDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware electricity payment history.  Current remainder is deliberately
/// not part of this cacheable envelope.
#[derive(Debug, Clone, PartialEq)]
pub struct ElectricityPaymentHistoryResultDto {
    pub records: Vec<ElectricityPaymentRecordDto>,
    pub empty: bool,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware electricity remainder.  A live balance is preferred whenever
/// the INFO/electricity proof is available, but a bounded stale value may be
/// returned during an outage.  Keeping the provenance on the bridge prevents
/// a cached balance from being rendered as a current one.
#[derive(Debug, Clone, PartialEq)]
pub struct ElectricityRemainderResultDto {
    pub remainder: f64,
    pub update_time: String,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware physical-education report.  The service's own no-result answer
/// is carried by `no_result` rather than by an absent envelope, so a student
/// with no record is distinguishable from an unreadable response.
#[derive(Debug, Clone, PartialEq)]
pub struct PhysicalExamResultDto {
    pub report: PhysicalExamReport,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware degree-program completion report.  The report is re-read from
/// the live service on every request; a read that fails after the adapter was
/// already prepared still reports the failure rather than a stale report.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgramCompletionResultDto {
    pub report: ProgramCompletion,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware teaching-evaluation questionnaire list.
///
/// The list is read live on every request: it is only rendered while the
/// questionnaire window is open, so a retained copy would present a closed
/// window as a list that still has work left in it.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentListResultDto {
    pub items: Vec<AssessmentListItemDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// One evaluation row.  The form route stays in Rust: the opaque reference is
/// what a later stage resolves, so a caller never receives a service path.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentListItemDto {
    pub name: String,
    pub evaluated: bool,
    pub reference: AssessmentRef,
}

/// One questionnaire the account may fill in, as the runtime hands it to an
/// editor.
///
/// It is a display copy: the service's submission state is not part of it, and
/// nothing here can be posted back.  A caller authors an answer set and the
/// runtime applies it to the form it holds, so the values that reach the
/// service are always the service's own text with these answers filled in.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentFormViewDto {
    pub course: String,
    /// The opaque row reference these answers must name again.
    pub reference: AssessmentRef,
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
    pub field_count: usize,
}

/// One person of one questionnaire, with their questions in page order.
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
/// Every score is bounded by the service's own accepted range, and the answer
/// shape must match the form position by position: an answer set built against
/// a different questionnaire is refused rather than partially applied.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentAnswersDto {
    /// The overall score.
    pub score: u32,
    /// The overall comment, or `None` to leave the current one.
    pub comment: Option<String>,
    pub teachers: Vec<AssessmentPersonAnswersDto>,
    pub assistants: Vec<AssessmentPersonAnswersDto>,
}

/// Source-aware e-invoice page.
///
/// The page is read live on every request and never served from a cached copy:
/// a retained page would present a superseded reimbursement state as the
/// current one.  Each row carries an opaque document reference; the service's
/// own record identifier never leaves Rust.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceListResultDto {
    pub records: Vec<InvoiceListItemDto>,
    /// The service's total record count across all pages.
    pub total: u64,
    /// The one-based page this result came from, as the caller asked for it.
    pub page: u32,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// One invoice row as exposed to the bridge.  It carries only the display
/// fields and an opaque document reference; no payer-identifying field, no
/// service route, and no record identifier crosses the boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceListItemDto {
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
    pub reference: InvoiceRef,
}

/// Source-aware invoice document bytes.
///
/// The bytes are the service's own PDF, already checked for its magic number
/// and bounded; an answer that was not that document is reported as a failure
/// rather than returned here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceDocumentResultDto {
    pub bytes: Vec<u8>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware course-reserve catalogue page.
///
/// The page is read live on every request and never served from a cached copy.
/// An empty `books` list with a zero `total` is the service's own answer that
/// the search matched nothing; a page that did not carry the service's result
/// counter is reported as a failure instead.
#[derive(Debug, Clone, PartialEq)]
pub struct ReservesSearchResultDto {
    pub books: Vec<ReservesBook>,
    /// The service's own match count across all pages.
    pub total: u64,
    /// The service's own page count for this query.
    pub page_count: u64,
    /// The one-based page this result came from, as the caller asked for it.
    pub page: u32,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware course-reserve book detail.
///
/// Only the fields the catalogue page prints cross the boundary; the service's
/// own book identifier stays inside Rust, and every cover or chapter URL is
/// already rewritten onto the service's own mapping origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservesDetailResultDto {
    pub book: ReservesBookDetail,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware CAB study-room catalogue.
///
/// The catalogue is read live on every request and never served from a cached
/// copy: a device can be withdrawn or reopened between requests, so a retained
/// catalogue would present an unusable room as reservable.  An empty `kinds`
/// list is the service's own answer that nothing is currently reservable; a
/// response that did not carry the service's envelope is a failure instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCatalogResultDto {
    pub kinds: Vec<LibraryRoomCatalogKindDto>,
    /// The number of reservable devices across every kind.
    pub room_count: u32,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// One group of reservable devices, with the devices themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCatalogKindDto {
    pub kind_id: u64,
    pub kind_name: String,
    pub rooms: Vec<LibraryRoomDto>,
}

/// One reservable study room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomDto {
    pub device_id: u64,
    pub name: String,
    pub min_reserve_minutes: u64,
}

/// Source-aware list of the account's own study-room reservations.
///
/// The record window is the caller's, bounded in Rust before any request, so a
/// caller cannot use this read to walk the account's history without bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomRecordsResultDto {
    pub records: Vec<LibraryRoomRecordDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// One reservation held by the account.
///
/// The service's own cancellation handle and each member's campus account name
/// are deliberately absent: no cancellation is reachable through this SDK, and
/// another person's account name has no business crossing this boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomRecordDto {
    pub name: String,
    pub device_name: String,
    pub kind_name: String,
    pub date: String,
    pub begin_time: String,
    pub end_time: String,
    pub members: Vec<LibraryRoomMemberDto>,
}

/// One participant of a reservation, by printed name only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomMemberDto {
    pub name: String,
}

/// Source-aware payroll receipt ledger.
///
/// The ledger is read live on every request and never served from a cached
/// copy: a retained statement would present a superseded disbursement as the
/// current one.  Amounts cross the boundary as exact integer cents, so no
/// caller has to round a decimal to read a payroll figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankPaymentLedgerResultDto {
    pub months: Vec<BankReceiptMonthDto>,
    /// The number of receipt rows across every month section.
    pub receipt_count: u32,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// One month section of payroll receipts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankReceiptMonthDto {
    pub month: String,
    pub receipts: Vec<BankReceiptDto>,
}

/// One payroll receipt row.  It carries only the columns the service prints;
/// no Cookie, route, or account value is included.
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

/// Source-aware graduate-income page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduateIncomeResultDto {
    pub records: Vec<GraduateIncomeRecordDto>,
    /// The service's total record count, when it reported one.
    pub total: Option<u64>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware sports-venue slot list.  The slot list is re-read from the
/// live service on every request: a venue's availability changes minute by
/// minute, so a retained copy would present a taken court as free.
#[derive(Debug, Clone, PartialEq)]
pub struct SportsResourcesResultDto {
    pub resources: SportsResources,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware sports-venue reservation list.
#[derive(Debug, Clone, PartialEq)]
pub struct SportsRecordsResultDto {
    pub records: Vec<SportsReservationRecord>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// One graduate-income row with exact integer cents.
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

/// Source-aware campus-card account. The account record contains only the
/// normalized display fields already safe for the Flutter boundary; the
/// account serial, card serial, phone number, cookies, and service tokens stay
/// inside Rust. A cache result is never flattened into the legacy account
/// shape because a stale balance must not be rendered as live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusCardAccountResultDto {
    pub account: crate::campus_card_read::CampusCardAccountDto,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Source-aware campus-card transaction history for one explicit query
/// context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusCardTransactionsResultDto {
    pub start_date: String,
    pub end_date: String,
    pub transaction_type: String,
    pub transactions: Vec<crate::campus_card_read::CampusCardTransactionDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// Safe bridge representation of one Learn course announcement. The request
/// session, course route, CSRF token, and response envelope remain owned by
/// Rust; the UI receives only the normalized announcement fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnAnnouncementDto {
    pub course_id: String,
    pub announcement_id: String,
    pub title: String,
    pub publisher: Option<String>,
    pub content: Option<String>,
    pub published_at: String,
    pub expires_at: Option<String>,
    pub read: Option<bool>,
    pub important: Option<bool>,
    pub favorited: Option<bool>,
    pub expired: bool,
}

/// Source-aware Learn announcement list.  A cache result is never flattened
/// into the legacy `Vec<LearnAnnouncementDto>` bridge shape, because callers
/// must be able to tell a live response from a verified fresh or stale cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAnnouncementListDto {
    pub course_id: String,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
    pub announcements: Vec<LearnAnnouncementDto>,
}

/// Read-only Learn course-file metadata. File IDs and download/preview URLs
/// remain inside Rust until a separate verified download flow exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnFileDto {
    pub id: String,
    pub title: String,
    pub suggested_filename: String,
    pub description: Option<String>,
    pub size: Option<String>,
    pub uploaded_at: Option<String>,
    pub file_type: Option<String>,
    /// Opaque, course-scoped category selector; the upstream ID stays in Rust.
    pub category_selector: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnFileListDto {
    pub course_id: String,
    pub files: Vec<LearnFileDto>,
    pub complete: bool,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnFileCategoryDto {
    pub selector: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnFileCategoryListDto {
    pub course_id: String,
    pub categories: Vec<LearnFileCategoryDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// Confirmation of a bounded download to a location explicitly chosen by the
/// user. No upstream ID, URL, cookie, body or destination path crosses back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnFileDownloadDto {
    pub course_id: String,
    pub file_id: String,
    pub bytes_written: u64,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnDiscussionDto {
    pub selector: String,
    pub title: String,
    pub publisher_name: String,
    pub published_at: String,
    pub last_reply_at: Option<String>,
    pub reply_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnDiscussionListDto {
    pub course_id: String,
    pub items: Vec<LearnDiscussionDto>,
    pub complete: bool,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
}

/// A course's three student homework buckets, with only temporary selectors.
/// Upstream assignment IDs and action URLs never cross the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnHomeworkDto {
    pub selector: String,
    pub title: String,
    pub state: String,
    pub due_at: String,
    pub late_due_at: Option<String>,
    pub submitted_at: Option<String>,
    pub graded_at: Option<String>,
    pub detail_available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnHomeworkListDto {
    pub course_id: String,
    pub items: Vec<LearnHomeworkDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnHomeworkAttachmentDto {
    pub kind: String,
    pub name: String,
    pub size: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnHomeworkDetailDto {
    pub selector: String,
    pub description: Option<String>,
    pub answer_content: Option<String>,
    pub submitted_content: Option<String>,
    pub attachments: Vec<LearnHomeworkAttachmentDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// A real course returned by the authenticated Learn course-list endpoint.
/// `course_id` is the identifier used by the announcement endpoint; it is
/// never generated or guessed by Flutter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnCourseDto {
    pub course_id: String,
    pub course_code: Option<String>,
    pub title: String,
    pub instructor: Option<String>,
    pub semester: Option<String>,
}

/// Source-aware Learn course-list envelope.  A cache hit is deliberately not
/// flattened into `Vec<LearnCourseDto>`: callers must be able to tell a fresh
/// Rust-owned cache from a live response and from a stale fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnCourseListDto {
    pub semester: String,
    pub stage: String,
    pub generated_at: String,
    pub source: String,
    pub status: String,
    pub error: Option<String>,
    pub courses: Vec<LearnCourseDto>,
}

/// One term from Learn's current-and-next-semester response. `first_day`
/// follows the teaching-week Monday rule used by the reference calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnTermDto {
    pub id: String,
    pub label: String,
    pub start_date: String,
    pub end_date: String,
    pub first_day: String,
    pub week_count: u32,
}

/// A live, account-bound read of the current and following term dates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnTermCalendarDto {
    pub current: LearnTermDto,
    pub upcoming: Vec<LearnTermDto>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// A bounded, verified JPEG from the university's fixed public calendar
/// origin. Flutter receives image bytes rather than a network URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchoolCalendarDto {
    pub latest_year: u32,
    pub year: u32,
    pub semester: String,
    pub language: String,
    pub image_bytes: Vec<u8>,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// One examination row. Undergraduate pages provide month/day and a session;
/// graduate calendar rows provide a full campus-local date and time in
/// `schedule_raw`. Missing graduate course codes/sequences/locations remain
/// empty, never synthesized from the title or another account's courses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusExamDto {
    pub course_code: String,
    pub course_sequence: String,
    pub course_name: String,
    pub exam_month: u8,
    pub exam_day: u8,
    pub exam_weekday: String,
    pub exam_session: String,
    pub schedule_raw: String,
    pub location: String,
    pub department: Option<String>,
    pub category: Option<String>,
    pub instructor: Option<String>,
    pub headcount: Option<u32>,
}

/// A stage-bound examination report. Undergraduate reads use the exam page;
/// graduate reads use explicit exam categories in the complete current-term
/// teaching calendar. The Runtime, not Flutter, selects the verified source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusExamReportDto {
    pub stage: String,
    pub exam_count: u32,
    pub exams: Vec<CampusExamDto>,
    /// Provenance is optional for compatibility with older fake gateways.
    /// The Rust runtime always supplies it for a production read.
    pub generated_at: Option<String>,
    pub source: Option<String>,
    pub status: Option<String>,
    pub error: Option<String>,
}

/// Safe account summary for the independently authenticated USEREG service.
/// Contact fields are masked before crossing the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseregAccountDto {
    pub username: String,
    pub contact_email: String,
    pub contact_phone: String,
    pub contact_landline: String,
    pub real_name: String,
    pub status: String,
    pub user_group: String,
    pub location: String,
    pub allowed_devices: u32,
}

/// One online USEREG device. The opaque portal identifiers and MAC address
/// remain in Rust so a caller can disconnect by the displayed list index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseregDeviceDto {
    pub index: u32,
    pub ip4: String,
    pub ip6: String,
    pub logged_at: String,
    pub auth_permission: String,
    pub mac_suffix: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseregBalanceDto {
    pub product_name: String,
    pub used_bytes: String,
    pub used_seconds: String,
    pub account_balance: String,
    pub settlement_date: String,
}

/// Explicitly classified TUNet state. `online` is true only when the portal
/// returned a positive signal and an explicit online field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunetNetworkStatusDto {
    pub state: String,
    pub online: bool,
    pub signal: String,
}

/// A classroom directory item.  The server-side search value remains inside
/// the Rust adapter; callers select a validated item by its list index when
/// requesting weekly state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassroomBuildingDto {
    pub name: String,
    pub week_number: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassroomStateDto {
    pub name: String,
    pub statuses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassroomStateResultDto {
    pub valid_week_numbers: Vec<u32>,
    pub current_week_number: u32,
    pub dates_of_current_week: Vec<String>,
    pub classroom_states: Vec<ClassroomStateDto>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElectricityRemainderDto {
    pub remainder: f64,
    pub update_time: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElectricityPaymentRecordDto {
    pub source_columns: Vec<String>,
    pub sequence: Option<u64>,
    pub occurred_at: String,
    pub amount: f64,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElectricityPaymentHistoryDto {
    pub records: Vec<ElectricityPaymentRecordDto>,
    pub empty: bool,
}

impl From<UseregAccountInfo> for UseregAccountDto {
    fn from(info: UseregAccountInfo) -> Self {
        Self {
            username: info.username,
            contact_email: mask_email(&info.contact_email),
            contact_phone: mask_phone(&info.contact_phone),
            contact_landline: mask_phone(&info.contact_landline),
            real_name: info.real_name,
            status: info.status,
            user_group: info.user_group,
            location: info.location,
            allowed_devices: info.allowed_devices.min(u32::MAX as usize) as u32,
        }
    }
}

impl From<UseregBalance> for UseregBalanceDto {
    fn from(balance: UseregBalance) -> Self {
        Self {
            product_name: balance.product_name,
            used_bytes: balance.used_bytes,
            used_seconds: balance.used_seconds,
            account_balance: balance.account_balance,
            settlement_date: balance.settlement_date,
        }
    }
}

fn map_usereg_device(index: usize, device: &UseregDevice) -> UseregDeviceDto {
    UseregDeviceDto {
        index: index.min(u32::MAX as usize) as u32,
        ip4: device.ip4.clone(),
        ip6: device.ip6.clone(),
        logged_at: device.logged_at.clone(),
        auth_permission: device.auth_permission.clone(),
        mac_suffix: device
            .mac
            .rsplit_once(':')
            .map(|(_, suffix)| format!("**:{suffix}"))
            .unwrap_or_else(|| "**".to_owned()),
    }
}

fn mask_email(value: &str) -> String {
    let Some((local, domain)) = value.split_once('@') else {
        return value.to_owned();
    };
    let mut chars = local.chars();
    let Some(first) = chars.next() else {
        return format!("***@{domain}");
    };
    format!("{first}***@{domain}")
}

fn mask_phone(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 4 {
        return value.to_owned();
    }
    let prefix: String = chars.iter().take(3).collect();
    let suffix: String = chars
        .iter()
        .rev()
        .take(2)
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}****{suffix}")
}

/// Projects one parsed study-room catalogue across the boundary.
///
/// Only the room kinds, devices and their shortest reservation cross; the
/// service's envelope, its message text and any account value stay inside Rust.
fn library_room_catalog_dto(catalog: LibraryRoomCatalog) -> Vec<LibraryRoomCatalogKindDto> {
    catalog
        .kinds
        .into_iter()
        .map(|kind| LibraryRoomCatalogKindDto {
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
        .collect()
}

/// Projects one parsed reservation across the boundary.
///
/// The service's cancellation handle and each member's campus account name are
/// dropped here, so neither can reach a bridge DTO.
fn library_room_record_dto(record: LibraryRoomRecord) -> LibraryRoomRecordDto {
    LibraryRoomRecordDto {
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
    }
}

fn tunet_status_dto(record: &TunetStatusRecord) -> TunetNetworkStatusDto {
    let state = match record.online_state() {
        TunetOnlineState::Online => "online",
        TunetOnlineState::Offline => "offline",
        TunetOnlineState::Unknown => "unknown",
    };
    let signal = match record.signal {
        TunetStatusSignal::Positive => "positive",
        TunetStatusSignal::Negative => "negative",
        TunetStatusSignal::Unknown => "unknown",
    };
    TunetNetworkStatusDto {
        state: state.to_owned(),
        online: record.online_state() == TunetOnlineState::Online && record.is_positive(),
        signal: signal.to_owned(),
    }
}

fn classroom_slot_status_name(status: &ClassroomSlotStatus) -> String {
    match status {
        ClassroomSlotStatus::Free => "free".to_owned(),
        ClassroomSlotStatus::Occupied => "occupied".to_owned(),
        ClassroomSlotStatus::Exam => "exam".to_owned(),
        ClassroomSlotStatus::Borrowed => "borrowed".to_owned(),
        ClassroomSlotStatus::Disabled => "disabled".to_owned(),
        ClassroomSlotStatus::Unknown { class_name } => {
            format!("unknown:{class_name}")
        }
    }
}

fn map_classroom_buildings(list: &ClassroomBuildingList) -> Vec<ClassroomBuildingDto> {
    list.buildings
        .iter()
        .map(|building| ClassroomBuildingDto {
            name: building.name.clone(),
            week_number: building.week_number,
        })
        .collect()
}

fn map_classroom_building_cache_payload(
    payload: &ClassroomBuildingCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> ClassroomBuildingsResultDto {
    ClassroomBuildingsResultDto {
        buildings: payload
            .buildings
            .iter()
            .map(|building| ClassroomBuildingDto {
                name: building.name.clone(),
                week_number: building.week_number,
            })
            .collect(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

fn map_classroom_state(
    result: crate::classroom_read::ClassroomStateResult,
) -> ClassroomStateResultDto {
    ClassroomStateResultDto {
        valid_week_numbers: result.valid_week_numbers,
        current_week_number: result.current_week_number,
        dates_of_current_week: result.dates_of_current_week.into_iter().collect(),
        classroom_states: result
            .classroom_states
            .into_iter()
            .map(|state| ClassroomStateDto {
                name: state.name,
                statuses: state
                    .status
                    .iter()
                    .map(classroom_slot_status_name)
                    .collect(),
            })
            .collect(),
    }
}

fn map_electricity_remainder(value: ElectricityRemainder) -> ElectricityRemainderDto {
    ElectricityRemainderDto {
        remainder: value.remainder,
        update_time: value.update_time,
    }
}

fn map_electricity_history_records(
    value: ElectricityPaymentHistory,
) -> Vec<ElectricityPaymentRecordDto> {
    value
        .records
        .into_iter()
        .map(|record| ElectricityPaymentRecordDto {
            source_columns: record.source_columns.into_iter().collect(),
            sequence: record.sequence,
            occurred_at: record.occurred_at,
            amount: record.amount,
            status: record.status,
        })
        .collect::<Vec<_>>()
}

fn map_electricity_history_cache_payload(
    payload: &ElectricityPaymentHistoryCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> ElectricityPaymentHistoryResultDto {
    let records = payload
        .records
        .iter()
        .map(|record| ElectricityPaymentRecordDto {
            source_columns: record.source_columns.clone(),
            sequence: record.sequence,
            occurred_at: record.occurred_at.clone(),
            amount: record.amount,
            status: record.status.clone(),
        })
        .collect::<Vec<_>>();
    ElectricityPaymentHistoryResultDto {
        empty: records.is_empty(),
        records,
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

fn map_electricity_remainder_cache_payload(
    payload: &ElectricityRemainderCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> ElectricityRemainderResultDto {
    ElectricityRemainderResultDto {
        remainder: payload.remainder,
        update_time: payload.update_time.clone(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

fn map_campus_card_account_cache_payload(
    payload: &CampusCardAccountCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> CampusCardAccountResultDto {
    CampusCardAccountResultDto {
        account: payload.account.clone(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

fn map_campus_card_transactions_cache_payload(
    payload: &CampusCardTransactionCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> CampusCardTransactionsResultDto {
    CampusCardTransactionsResultDto {
        start_date: payload.start_date.clone(),
        end_date: payload.end_date.clone(),
        transaction_type: payload.transaction_type.clone(),
        transactions: payload.transactions.clone(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

impl From<NewsItem> for InfoNewsItemDto {
    fn from(item: NewsItem) -> Self {
        Self {
            id: item.id,
            title: item.title,
            link: item.link.as_str().to_owned(),
            published_at: item.published_at,
            source: item.source,
            topped: item.topped,
            channel: item.channel.as_str().to_owned(),
            favorited: item.favorited,
        }
    }
}

impl From<NewsPage> for InfoNewsPageDto {
    fn from(page: NewsPage) -> Self {
        let generated_at = Utc::now().to_rfc3339();
        Self {
            feed: match page.feed {
                crate::info_news::NewsFeedKind::List => "list",
                crate::info_news::NewsFeedKind::Search => "search",
                crate::info_news::NewsFeedKind::Favorite => "favorites",
                crate::info_news::NewsFeedKind::Subscription => "subscription",
            }
            .to_owned(),
            empty: page.items.is_empty(),
            items: page.items.into_iter().map(Into::into).collect(),
            generated_at: Some(generated_at),
            source: Some("live".to_owned()),
            status: Some("ready".to_owned()),
            error: None,
        }
    }
}

impl From<NewsDetail> for InfoNewsDetailDto {
    fn from(detail: NewsDetail) -> Self {
        Self {
            id: detail.id,
            title: detail.title,
            content_html: detail.content_html,
            summary: detail.summary,
            attachments: detail
                .attachments
                .into_iter()
                .map(|attachment| InfoNewsAttachmentDto {
                    id: attachment.id,
                    name: attachment.name,
                })
                .collect(),
        }
    }
}

fn map_learn_announcement(announcement: LearnAnnouncement) -> LearnAnnouncementDto {
    LearnAnnouncementDto {
        course_id: announcement.course_id,
        announcement_id: announcement.announcement_id,
        title: announcement.title,
        publisher: announcement.publisher,
        content: announcement.content,
        published_at: announcement.published_at.to_rfc3339(),
        expires_at: announcement.expires_at.map(|value| value.to_rfc3339()),
        read: announcement.read,
        important: announcement.important,
        favorited: announcement.favorited,
        expired: announcement.expired,
    }
}

fn map_learn_course(record: &LearnCourseRecord, fallback_semester: &str) -> Option<LearnCourseDto> {
    let course_id = record
        .id()
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))?
        .to_owned();
    let title = record
        .title()
        .map(str::trim)
        .filter(|value| !value.is_empty())?
        .to_owned();
    let optional = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
            .map(str::to_owned)
    };

    Some(LearnCourseDto {
        course_id,
        course_code: optional(record.code()),
        title,
        instructor: optional(record.instructor.as_deref()),
        semester: optional(record.semester.as_deref()).or_else(|| {
            (!fallback_semester.trim().is_empty()).then(|| fallback_semester.to_owned())
        }),
    })
}

fn map_exam_record(record: RegistrarExamRecord) -> CampusExamDto {
    let weekday = match record.schedule.weekday {
        RegistrarExamWeekday::Monday => "monday",
        RegistrarExamWeekday::Tuesday => "tuesday",
        RegistrarExamWeekday::Wednesday => "wednesday",
        RegistrarExamWeekday::Thursday => "thursday",
        RegistrarExamWeekday::Friday => "friday",
        RegistrarExamWeekday::Saturday => "saturday",
        RegistrarExamWeekday::Sunday => "sunday",
    };
    let session = match record.schedule.session {
        RegistrarExamSession::Morning => "morning",
        RegistrarExamSession::Afternoon => "afternoon",
        RegistrarExamSession::Evening => "evening",
    };

    CampusExamDto {
        course_code: record.course_code,
        course_sequence: record.course_sequence,
        course_name: record.course_name,
        exam_month: record.schedule.month,
        exam_day: record.schedule.day,
        exam_weekday: weekday.to_owned(),
        exam_session: session.to_owned(),
        schedule_raw: record.schedule.raw,
        location: record.location,
        department: record.department,
        category: record.category,
        instructor: record.instructor,
        headcount: record.headcount,
    }
}

fn map_exam_report(records: Vec<RegistrarExamRecord>) -> CampusExamReportDto {
    let exam_count = records.len().try_into().unwrap_or(u32::MAX);
    CampusExamReportDto {
        stage: "undergraduate".to_owned(),
        exam_count,
        exams: records.into_iter().map(map_exam_record).collect(),
        generated_at: Some(Utc::now().to_rfc3339()),
        source: Some("live".to_owned()),
        status: Some("ready".to_owned()),
        error: None,
    }
}

fn map_exam_report_with_provenance(
    records: Vec<RegistrarExamRecord>,
    generated_at: String,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> CampusExamReportDto {
    let mut report = map_exam_report(records);
    report.generated_at = Some(generated_at);
    report.source = Some(source.to_owned());
    report.status = Some(status.to_owned());
    report.error = error;
    report
}

struct UseregPendingLogin {
    adapter: UseregAdapter,
    page: crate::usereg_adapter::UseregLoginPage,
    credentials: UseregLoginCredentials,
    identity_owner: UserIdentity,
    transport: crate::transport::CampusHttpTransport,
    created_at: std::time::Instant,
    captcha_ready: bool,
    remember_credentials: bool,
}

/// State of the process-local startup/session-resume gate.
///
/// A retryable local failure (for example, a temporarily unavailable private
/// vault) is different from an authentication request whose result is
/// unknown.  The latter must remain consumed so a later cache read cannot
/// replay a one-time login or handoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResumeAttemptState {
    Ready,
    RetryableLocalFailure,
    Consumed,
}

/// Describes a portal proof obtained while rebuilding a service after an
/// expired Identity session. A Cookie-first Identity recovery has already
/// made an account-bound portal/CSRF request in the current recovery chain, so
/// the dependent service must reuse that proof instead of immediately
/// issuing the same shared portal probe again. A primary-password recovery
/// only proves Identity; it still needs the normal target-service portal
/// proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CurrentRecoveryPortalProof {
    None,
    CookieRevalidated,
}

const SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION: u32 = 4;
const SEMESTER_SCHEDULE_CACHE_SERVICE: &str = "registrar-semester-schedule-v4";
const SEMESTER_SCHEDULE_CACHE_INDEX_SCHEMA_VERSION: u32 = 1;
const SEMESTER_SCHEDULE_CACHE_INDEX_SERVICE: &str = "registrar-semester-schedule-index-v1";
// Reference clients keep the complete course/calendar payload as durable local
// state. The six-hour window controls whether a live refresh is preferred. A
// stale payload remains useful during an outage, but it must not survive long
// enough to make an old semester look like the current timetable. The bound
// is deliberately much longer than one normal semester while remaining
// finite; its provenance is always returned as `source=cache,status=stale`.
const SEMESTER_SCHEDULE_CACHE_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
const SEMESTER_SCHEDULE_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(365 * 24 * 60 * 60);

// Runtime overview caches use an account-bound envelope instead of the legacy
// generic CampusOverview payload.  The version bump intentionally invalidates
// old files that do not carry owner and academic-stage evidence.
// Version 4 retains all open assignments and their course labels. Older
// five-item previews cannot prove that a future calendar week has no deadlines.
const CAMPUS_OVERVIEW_CACHE_SCHEMA_VERSION: u32 = 4;
const CAMPUS_OVERVIEW_CACHE_SERVICE: &str = "overview-v3";
const CAMPUS_OVERVIEW_CACHE_MAX_AGE: Duration = Duration::from_secs(15 * 60);
// The overview is keyed by a wall-clock day and contains time-sensitive
// courses/todos.  It is useful during a short outage, but an old "today"
// snapshot must not remain an offline success indefinitely.  Keep this
// separate from the fresh window so the bridge can report `cache/stale` only
// inside a deliberate, finite recovery period.
const CAMPUS_OVERVIEW_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

// Grades are slow-changing, but a successful live response is still preferred
// whenever the Registrar proof is available.  The durable value is only a
// same-account, same-stage, same-semester fallback and always carries its
// original observation time across the bridge.
const REGISTRAR_GRADES_CACHE_SCHEMA_VERSION: u32 = 1;
const REGISTRAR_GRADES_CACHE_SERVICE: &str = "registrar-grades-v1";
const REGISTRAR_GRADES_CACHE_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const REGISTRAR_GRADES_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(365 * 24 * 60 * 60);
// Grades and exams are stored under semester-specific paths.  Keep a small
// account/stage-bound pointer as a fast restart hint, but never treat it as
// proof of a live Registrar session.  The bounded payload scanner below is
// retained for older installations and partial writes that have no pointer.
const REGISTRAR_CURRENT_SEMESTER_CACHE_SCHEMA_VERSION: u32 = 1;
const REGISTRAR_CURRENT_SEMESTER_CACHE_SERVICE: &str = "registrar-current-semester-v1";
const REGISTRAR_CURRENT_SEMESTER_CACHE_MAX_STALE_AGE: Duration =
    Duration::from_secs(365 * 24 * 60 * 60);

// The public exam page changes more often around examination periods, so use a
// shorter fallback window.  It is still the complete normalized page; no
// date filter or synthetic calendar timestamp is added by the cache.
const REGISTRAR_EXAMS_CACHE_SCHEMA_VERSION: u32 = 1;
const REGISTRAR_EXAMS_CACHE_SERVICE: &str = "registrar-undergraduate-exams-v1";
const REGISTRAR_EXAMS_CACHE_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
const REGISTRAR_EXAMS_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

// Reference clients keep the current semester and enrolled course list for
// six hours.  Announcements, assignments, grades and other time-sensitive
// reads intentionally remain live-only; only this slow-changing metadata is
// eligible for the durable fallback.
const LEARN_CACHE_SCHEMA_VERSION: u32 = 2;
const LEARN_SEMESTER_CACHE_SERVICE: &str = "learn-current-semester-v2";
const LEARN_COURSE_LIST_CACHE_SERVICE: &str = "learn-course-list-v2";
const LEARN_CACHE_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
// The course list is scoped to a concrete semester, so it remains useful
// during a longer outage than announcements.  It must still have a finite
// fallback lifetime: an old enrollment list must not be advertised forever as
// a usable cache or silently outlive the semester's add/drop changes.
const LEARN_COURSE_LIST_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const LEARN_ANNOUNCEMENT_CACHE_SCHEMA_VERSION: u32 = 1;
const LEARN_ANNOUNCEMENT_CACHE_SERVICE: &str = "learn-announcement-list-v1";
const LEARN_ANNOUNCEMENT_CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 60);
const LEARN_ANNOUNCEMENT_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

// INFO news is more volatile than a semester course list, but a short-lived
// fresh cache prevents every page opening from repeating the same request.
// A bounded stale window provides useful offline continuity without showing
// an indefinitely old announcement feed as if it were current.
const INFO_NEWS_CACHE_SCHEMA_VERSION: u32 = 1;
const INFO_NEWS_CACHE_SERVICE: &str = "info-news-page-v1";
const INFO_NEWS_CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 60);
const INFO_NEWS_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const INFO_NEWS_MAX_PAGE_SIZE: u32 = 100;
const INFO_NEWS_DETAIL_CACHE_SCHEMA_VERSION: u32 = 1;
const INFO_NEWS_DETAIL_CACHE_SERVICE: &str = "info-news-detail-v1";
const INFO_NEWS_DETAIL_CACHE_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
const INFO_NEWS_DETAIL_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const LIBRARY_AREA_CACHE_SCHEMA_VERSION: u32 = 1;
const LIBRARY_AREA_CACHE_SERVICE: &str = "library-area-tree-v1";
const LIBRARY_AREA_CACHE_MAX_AGE: Duration = Duration::from_secs(12 * 60 * 60);
const LIBRARY_AREA_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const LIBRARY_SEGMENT_CACHE_SCHEMA_VERSION: u32 = 1;
const LIBRARY_SEGMENT_CACHE_SERVICE: &str = "library-day-segments-v1";
const LIBRARY_SEGMENT_CACHE_MAX_AGE: Duration = Duration::from_secs(12 * 60 * 60);
const LIBRARY_SEGMENT_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const CLASSROOM_BUILDING_CACHE_SCHEMA_VERSION: u32 = 1;
const CLASSROOM_BUILDING_CACHE_SERVICE: &str = "classroom-building-directory-v1";
const CLASSROOM_BUILDING_CACHE_MAX_AGE: Duration = Duration::from_secs(12 * 60 * 60);
const CLASSROOM_BUILDING_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const ELECTRICITY_HISTORY_CACHE_SCHEMA_VERSION: u32 = 1;
const ELECTRICITY_HISTORY_CACHE_SERVICE: &str = "electricity-payment-history-v1";
const ELECTRICITY_HISTORY_CACHE_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
const ELECTRICITY_HISTORY_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
// Electricity remainder is more volatile than payment history, so the
// fresh window is short.  A finite stale window still lets the user see the
// last verified reading during a portal outage, but the bridge always marks
// it as cache/stale and never presents it as a current balance.
const ELECTRICITY_REMAINDER_CACHE_SCHEMA_VERSION: u32 = 1;
const ELECTRICITY_REMAINDER_CACHE_SERVICE: &str = "electricity-remainder-v1";
const ELECTRICITY_REMAINDER_CACHE_MAX_AGE: Duration = Duration::from_secs(15 * 60);
const ELECTRICITY_REMAINDER_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(24 * 60 * 60);
// The card account changes when a transaction posts or a card is replaced,
// so prefer a live read fairly often. A bounded one-day fallback keeps the
// last verified balance useful during a short card/portal outage without
// allowing an indefinitely old balance to masquerade as current data.
const CAMPUS_CARD_ACCOUNT_CACHE_SCHEMA_VERSION: u32 = 1;
const CAMPUS_CARD_ACCOUNT_CACHE_SERVICE: &str = "campus-card-account-v1";
const CAMPUS_CARD_ACCOUNT_CACHE_MAX_AGE: Duration = Duration::from_secs(15 * 60);
const CAMPUS_CARD_ACCOUNT_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const CAMPUS_CARD_TRANSACTION_CACHE_SCHEMA_VERSION: u32 = 1;
const CAMPUS_CARD_TRANSACTION_CACHE_SERVICE: &str = "campus-card-transactions-v1";
const CAMPUS_CARD_TRANSACTION_CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 60);
const CAMPUS_CARD_TRANSACTION_CACHE_MAX_STALE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LearnSemesterCachePayload {
    /// A one-way owner binding retained inside the envelope as a second
    /// boundary after the account-scoped path. The username is never stored.
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    first_day: NaiveDate,
    last_day: NaiveDate,
    available_semesters: Vec<String>,
    generated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LearnCourseListCachePayload {
    /// A one-way owner binding retained inside the envelope as a second
    /// boundary after the account/semester/stage path.
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    generated_at: DateTime<Utc>,
    courses: Vec<LearnCourseDto>,
}

/// Only normalized, non-sensitive schedule data is persisted. The cache path
/// is already scoped by account, semester, and academic stage; these fields are
/// retained in the payload as a second validation boundary before reuse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SemesterScheduleCachePayload {
    /// A one-way owner binding retained inside the envelope as a second
    /// boundary after the account/stage path.
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    first_day: NaiveDate,
    last_day: NaiveDate,
    generated_at: DateTime<Utc>,
    events: Vec<ScheduleItem>,
}

/// A small account/stage-bound pointer to the most recently verified full
/// schedule. The calendar itself is stored at a semester-specific path; this
/// index only lets `semester=auto` recover the last exact semester after a
/// process restart without guessing from today's date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SemesterScheduleCacheIndexPayload {
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    first_day: NaiveDate,
    last_day: NaiveDate,
    generated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct CampusOverviewCachePayload {
    /// A one-way owner binding retained inside the envelope as a second
    /// boundary after the account/stage-scoped path.
    account_scope: String,
    stage: AcademicStage,
    date: NaiveDate,
    generated_at: DateTime<Utc>,
    overview: CampusOverview,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RegistrarGradesCachePayload {
    /// A one-way owner binding retained in the payload as a second boundary
    /// after the account-hashed path.  The username never enters this file.
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    report_kind: Option<String>,
    generated_at: DateTime<Utc>,
    courses: Vec<crate::api::academic::CampusGradeDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RegistrarExamsCachePayload {
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    generated_at: DateTime<Utc>,
    #[serde(default)]
    calendar_window: Option<(NaiveDate, NaiveDate)>,
    exams: Vec<CampusExamDto>,
}

/// A non-sensitive account/stage pointer to the most recently observed
/// Registrar semester.  It only resolves a cache filename after restart; the
/// corresponding grade/exam envelope must still pass its own validation and
/// the live Registrar session is never inferred from this record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RegistrarCurrentSemesterCachePayload {
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    generated_at: DateTime<Utc>,
}

/// Normalized INFO list/search data only. Cookies, CSRF values, response
/// bodies and detail HTML are never persisted. The complete request context
/// is repeated in the payload so an attacker or stale file cannot make one
/// account/query/page appear to belong to another request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct InfoNewsPageCachePayload {
    account_scope: String,
    feed: String,
    page: u32,
    page_size: u32,
    source_id: Option<String>,
    channel_id: Option<String>,
    keyword: String,
    channel_filter_label: Option<String>,
    exact_match: bool,
    generated_at: DateTime<Utc>,
    items: Vec<InfoNewsItemDto>,
}

/// A detail cache is valid only for an article/link pair that Rust previously
/// received from an authenticated INFO list or search response.  The link is
/// repeated in the payload so a cache file cannot be rebound to a different
/// server route merely by reusing an article id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct InfoNewsDetailCachePayload {
    account_scope: String,
    article_id: String,
    bound_link: String,
    generated_at: DateTime<Utc>,
    title: String,
    content_html: String,
    summary: String,
    attachments: Vec<InfoNewsAttachmentDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LibraryAreaTreeCachePayload {
    account_scope: String,
    generated_at: DateTime<Utc>,
    areas: Vec<crate::library_read::LibraryAreaDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LibraryDaySegmentsCachePayload {
    account_scope: String,
    section_id: u64,
    generated_at: DateTime<Utc>,
    segments: Vec<crate::library_read::LibraryDaySegmentDto>,
}

/// The display name and default week are safe to cache. The server-side
/// `search_name` selector is intentionally not persisted; a weekly matrix
/// request must re-read a live, adapter-bound directory proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ClassroomBuildingCacheRecord {
    name: String,
    week_number: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ClassroomBuildingCachePayload {
    account_scope: String,
    generated_at: DateTime<Utc>,
    buildings: Vec<ClassroomBuildingCacheRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ElectricityPaymentHistoryCacheRecord {
    source_columns: Vec<String>,
    sequence: Option<u64>,
    occurred_at: String,
    amount: f64,
    status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ElectricityPaymentHistoryCachePayload {
    account_scope: String,
    generated_at: DateTime<Utc>,
    records: Vec<ElectricityPaymentHistoryCacheRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ElectricityRemainderCachePayload {
    account_scope: String,
    generated_at: DateTime<Utc>,
    remainder: f64,
    update_time: String,
}

/// Only normalized account presentation data is persisted. The parser's
/// account serial and card serial are deliberately not part of
/// `CampusCardAccount`, so this payload cannot become a credential or card
/// identity store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CampusCardAccountCachePayload {
    account_scope: String,
    generated_at: DateTime<Utc>,
    account: crate::campus_card_read::CampusCardAccountDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CampusCardTransactionCachePayload {
    account_scope: String,
    start_date: String,
    end_date: String,
    transaction_type: String,
    generated_at: DateTime<Utc>,
    transactions: Vec<crate::campus_card_read::CampusCardTransactionDto>,
}

/// Only announcement metadata is persisted.  The Learn list endpoint can
/// include a base64-encoded body; keeping that body in the durable list cache
/// would make a cache unexpectedly hold a large, markup-bearing document. A
/// cache hit therefore returns `content = None` and the live path remains the
/// source of the full announcement body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LearnAnnouncementCacheRecord {
    course_id: String,
    announcement_id: String,
    title: String,
    publisher: Option<String>,
    published_at: String,
    expires_at: Option<String>,
    read: Option<bool>,
    important: Option<bool>,
    favorited: Option<bool>,
    expired: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LearnAnnouncementCachePayload {
    account_scope: String,
    semester: String,
    stage: AcademicStage,
    course_id: String,
    generated_at: DateTime<Utc>,
    announcements: Vec<LearnAnnouncementCacheRecord>,
}

#[derive(Debug, Clone, PartialEq)]
struct SemesterScheduleSnapshot {
    payload: SemesterScheduleCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
}

#[derive(Debug, Clone)]
struct SemesterScheduleCacheCandidate {
    payload: SemesterScheduleCachePayload,
    /// `None` means the candidate came from the current in-memory snapshot.
    /// A path is retained for durable candidates so a valid legacy file can
    /// be copied into the semester-scoped format without changing its data.
    path: Option<PathBuf>,
}

/// An opaque Rust runtime that owns all authenticated service state.
#[cfg_attr(feature = "ffi-bridge", frb(opaque))]
pub struct CampusRuntime {
    identity: IdentitySessionOrchestrator,
    coordinator: SessionCoordinator,
    resolver: Option<CampusOverviewResolver>,
    /// Learn is independently usable once its course home, semester, and
    /// CSRF evidence are proven. Registrar has a separate handoff and must
    /// not make valid Learn reads depend on its availability.
    learn_source: Option<Arc<CampusLiveDataSource>>,
    grades_source: Option<Arc<CampusLiveDataSource>>,
    info_adapter: Option<InfoSessionAdapter>,
    info_roaming_url: Option<crate::info::OpaqueUrl>,
    thos: thos_runtime::ThosRuntimeState,
    // List row ids need not be detail xxids. Retain the actual returned link
    // for this account only; private, bounded and never persisted or logged.
    info_news_links: HashMap<String, String>,
    info_news_link_owner: Option<String>,
    info_news_link_generation: u64,
    info_subscription_selectors: HashMap<String, String>,
    info_subscription_owner: Option<String>,
    info_subscription_at: Option<std::time::Instant>,
    // Adding a subscription is not idempotent on the service: the same
    // condition sent twice becomes two rules.  Remember exactly which
    // conditions this session has already dispatched so a repeat is refused
    // until a fresh subscription read replaces the set.
    info_news_dispatched_subscriptions: HashSet<String>,
    // A favorite write changes the `favorited` flag a cached list or search
    // page still carries.  Remember the account and instant of the last
    // accepted write so an older page cache is not reused as if it were
    // current.  Only list/search payloads can carry that flag; the favorites
    // and subscription reads are never served from cache.
    info_news_favorite_write_epoch: Option<(String, DateTime<Utc>)>,
    library_adapter: Option<LibraryReadAdapter>,
    // Establishing Library already performs and strictly parses the area-tree
    // read. Retain that exact value only until the first public tree read so
    // session proof does not immediately duplicate the same GET.
    library_area_tree_prefetch: Option<crate::library_read::LibraryAreaTreeDto>,
    // Keep the server-proven directory levels separate. An area-tree root is
    // a library, not a seat section accepted by /areadays/{section_id}.
    library_root_ids: HashSet<u64>,
    library_floor_ids: HashSet<u64>,
    library_seat_section_ids: HashSet<u64>,
    library_seat_hierarchy_active: bool,
    library_confirmed_seat_windows: HashMap<u64, Vec<crate::library_read::LibraryDaySegmentDto>>,
    // The live seat inventory of one section's opening window, reduced to what
    // a booking needs and nothing else.  It is keyed by the section *and* the
    // window, so the seat proof and the window proof come from the same read: a
    // seat the inventory marked free at 08:00 must not be bookable against a
    // window read for 20:00.  A seat is bookable only if this exact read
    // returned it as available, and the category is that read's own
    // `area_type`, so neither the seat nor its category can be supplied by a
    // caller.
    library_confirmed_seats: HashMap<(u64, u64), HashMap<u64, ConfirmedLibrarySeat>>,
    // Area/section ids are server-provided context. They are repopulated by
    // a live or cached area-tree read before a day-segment cache is reused.
    library_section_ids: HashSet<u64>,
    classroom_adapter: Option<ClassroomReadAdapter>,
    classroom_buildings: Option<ClassroomBuildingList>,
    // The directory shown to Flutter, including a directory restored from
    // cache.  The server-side search selector is intentionally absent; this
    // context is only used to reject a stale building index before a live
    // matrix request.
    classroom_cached_directory: Option<Vec<ClassroomBuildingCacheRecord>>,
    electricity_adapter: Option<DormElectricityAdapter>,
    electricity_proof: Option<ElectricityBusinessProof>,
    // The same real remainder read that establishes the electricity service
    // can satisfy the caller's first remainder request. Retain it only until
    // that first read (or another electricity operation) consumes it.
    electricity_remainder_prefetch: Option<ElectricityRemainder>,
    physical_exam_adapter: Option<PhysicalExamAdapter>,
    physical_exam_proof: Option<PhysicalExamBusinessProof>,
    // The degree-program adapter is prepared per confirmed INFO session; the
    // completion report itself is re-read live on every request.
    program_adapter: Option<ProgramAdapter>,
    program_proof: Option<ProgramBusinessProof>,
    // The evaluation adapter is likewise prepared per confirmed INFO session.
    // Its route table holds the per-row form paths, which never leave Rust.
    assessment_adapter: Option<AssessmentAdapter>,
    assessment_proof: Option<AssessmentBusinessProof>,
    // The questionnaire form most recently read from the list, with its
    // answers.  It is held so a submission sends the service's own page rather
    // than a body a caller built, and it is dropped whenever the session or
    // the list generation it belongs to is replaced.
    pending_assessment_form: Option<AssessmentEvaluation>,
    // The e-invoice adapter is prepared per confirmed INFO session.  Its
    // document identifiers stay in the adapter, so a superseded list read
    // leaves no resolvable reference behind.
    invoice_adapter: Option<InvoiceAdapter>,
    invoice_proof: Option<InvoiceBusinessProof>,
    // The payroll adapter is prepared per confirmed INFO session.  One adapter
    // serves one ledger; both ledgers of the same host hold their own proof.
    bank_payment_adapter: Option<BankPaymentAdapter>,
    bank_payment_proof: Option<BankPaymentBusinessProof>,
    // The graduate-income adapter is prepared on its own mapping.
    graduate_income_adapter: Option<GraduateIncomeAdapter>,
    graduate_income_proof: Option<GraduateIncomeBusinessProof>,
    // The sports-venue adapter is prepared per confirmed INFO session, on its
    // own mapping.  It holds no order: this runtime reads resources and
    // records only, so no booking token can be acted on from here.
    sports_adapter: Option<SportsAdapter>,
    sports_proof: Option<SportsBusinessProof>,
    // The course-reserve adapter is prepared per confirmed INFO session, on its
    // own mapping.  The service's book identifiers stay in the adapter, so a
    // superseded search leaves no resolvable reference behind.
    reserves_adapter: Option<ReservesAdapter>,
    reserves_proof: Option<ReservesBusinessProof>,
    // CAB has a service-owned Identity handoff and account probe. The pid is
    // retained only inside Runtime and must match the active Identity user
    // before either read is treated as proved.
    library_room_adapter: Option<LibraryRoomAdapter>,
    library_room_proof: Option<LibraryRoomBusinessProof>,
    library_room_account_pid: Option<String>,
    card_client: Option<CampusCardClient>,
    card_session: Option<CampusCardSession>,
    // One initial target-auth chain per explicit login. Retain after failure
    // or cancellation so separate views cannot replay a consumed handoff.
    card_auth_attempted: bool,
    terminal_interactive_auth: bool,
    // Public SDK callers explicitly complete a card-target password prompt
    // through the service facade. This is not an account domain or a stored
    // credential, and is disabled for App-owned runtimes.
    sdk_card_password_interaction: bool,
    validation_workspace: Option<ValidationWorkspace>,
    pending_card_password: Option<card_auth::CardPasswordBoundary>,
    usereg_adapter: Option<UseregAdapter>,
    usereg_pending: Option<UseregPendingLogin>,
    login_services: login_services::LoginServicesState,
    // Retain the last explicitly proved SelfService account label when its
    // access session expires through an Identity/logout transition. This is
    // display context only, never a restore credential or proof.
    self_service_account_username: Option<String>,
    self_service_account_owner: Option<String>,
    usereg_resume_allowed: bool,
    usereg_devices: Vec<UseregDevice>,
    // Incremented whenever the current list is replaced or discarded. Public
    // DeviceRef values carry this generation so a refresh cannot retarget an
    // old row index at a different server-side device.
    usereg_devices_generation: u64,
    // A verified, process-local target for an explicitly requested portal
    // disconnect. It is not persisted and is not an authentication session.
    tunet_connection_target: Option<TunetConnectionTarget>,
    primary_password: Option<String>,
    // Explicit per-login consent only; never inferred from cookie presence.
    trust_device_requested: bool,
    // Standalone validation never restores, overwrites, or exports App cookies.
    persist_sessions: bool,
    // The SDK's opt-in Identity checkpoint is written once per primary
    // authentication boundary. Its Runtime still uses one in-memory Cookie
    // jar for service handoffs, but later service/SelfService cookies must not
    // be copied back into the Identity checkpoint.
    sdk_identity_snapshot_once: bool,
    identity_snapshot_written: bool,
    // Every persistent runtime carries its own Rust-selected application data
    // root. Tests can inject an isolated root; production always uses the
    // private application directory. This avoids process-global environment
    // state while keeping all credential/session I/O inside Rust.
    persistence_root: PathBuf,
    // User-entered credentials have their own host-selected storage root.
    // This is independent from session snapshots and is split by Auth domain
    // again inside credential_store.
    credential_store_root: PathBuf,
    // Captured at construction/explicit login, never refreshed by a late read.
    recovery_lease: Option<crate::session_persistence::SessionLease>,
    portal_bootstrapped: bool,
    // Set only when the current service-refresh chain revalidated Identity
    // from the existing Cookie jar. It is intentionally scoped to the
    // in-memory refresh chain and never persisted as service proof.
    current_recovery_portal_proof: CurrentRecoveryPortalProof,
    service_refresh_depth: u32,
    // In-memory only: coalesce failed root establishment from multiple views.
    portal_failure: Option<(std::time::Instant, String)>,
    // A target-specific ticket may have been consumed even on cancellation.
    // Coalesce failure across dependent features until the next explicit login.
    registrar_handoff_failure: Option<&'static str>,
    registrar_grade_handoff_failure: Option<&'static str>,
    service_second_factor: Option<PendingServiceSecondFactor>,
    portal_csrf: Option<crate::protocol::CsrfToken>,
    // Debug validation owns a finite request batch. Retain the authenticated
    // runtime for inspection afterwards, but never let UI auto-loads bypass
    // its skip-passed ledger. A normal non-validation runtime is unaffected.
    live_validation_finished: bool,
    // A restored snapshot is only a starting point. The first production
    // runtime created from it must re-probe the portal and rebuild downstream
    // adapters; this flag is never exposed as service proof.
    restored_session: bool,
    // Account context survives an expired Cookie snapshot, but it is not a
    // service proof. It is used only to scope caches and, when the metadata
    // explicitly records a prior remember-credentials opt-in, locate the
    // matching private-vault entry for one bounded primary login.
    resume_account_metadata: Option<crate::session_persistence::ResumeAccountMetadata>,
    resume_attempt: ResumeAttemptState,
    // At most one automatic, password-free recovery is allowed per service in
    // one expiry cycle. Failed results remain in the map so later readers
    // reuse the same bounded failure; a successful, re-proven service clears
    // both entries and can recover again after a later independent expiry.
    automatic_refresh_attempted: HashSet<ServiceId>,
    automatic_refresh_results: HashMap<ServiceId, Result<(), String>>,
    recovery: RecoveryLifecycle,
    semester: String,
    semester_config: String,
    semester_first_day: Option<NaiveDate>,
    semester_last_day: Option<NaiveDate>,
    semester_schedule_snapshot: Option<SemesterScheduleSnapshot>,
    learn_course_ids: Vec<String>,
    learn_course_records: Option<Vec<LearnCourseRecord>>,
    learn_homework: learn_homework_runtime::HomeworkRuntimeState,
    // The constructor's bool is only a preferred first probe. Production
    // runtimes resolve the academic stage from one successful, stage-specific
    // Registrar calendar proof before exposing academic data.
    stage_preference: AcademicStage,
    stage: AcademicStage,
    stage_auto_detection: bool,
    // A user-selected stage prevents automatic detection from silently
    // replacing the user's choice after an INFO failure.  Its provenance is
    // also kept in Rust-owned recovery metadata/private credentials so a
    // later automatic login uses the same route.
    stage_selection_explicit: bool,
    stage_detected: bool,
    cache_path: PathBuf,
    fingerprint: String,
    trusted_device_status: Option<String>,
    // This warning is intentionally coarse. It tells the user that the
    // explicit opt-in could not be persisted without exposing a vault
    // error, account key, or password.
    credential_storage_warning: Option<String>,
    remember_credentials: bool,
    credentials_persisted: bool,
    // A remembered password may be read once at a clearly classified
    // credential boundary after the initial login. Never keep the loaded
    // value in Runtime state after the boundary attempt.
    private_credential_attempted: bool,
    credential_username: Option<String>,
    credential_recovery_attempted: bool,
    // A private-vault recovery can itself stop at the primary second-factor
    // boundary.  Remember that this is a recovery-only challenge so an
    // explicit code completion finishes Identity only; it must not fan out
    // into every downstream handoff as a normal fresh login would.
    recovery_only_pending_second_factor: bool,
    portal_password_required: bool,
    last_error: Option<String>,
    last_info_failure_code: Option<&'static str>,
    // Keep the source-owned fixed diagnostic for the public SDK adapter; the
    // legacy bridge still receives only its compatibility error string.
    last_usereg_failure_code: Option<&'static str>,
    // The evaluation service's closed-window answer is a business state, not a
    // transport failure, so it is kept as its own code for the SDK to map.
    last_assessment_failure_code: Option<&'static str>,
    // The invoice service's explicit deployment/parse answer is likewise mapped
    // by the SDK from a stable code instead of from message text.
    last_invoice_failure_code: Option<&'static str>,
    // The payroll and income services answer with an explicit deployment shape
    // too, so their failures are mapped from a stable code as well.
    last_bank_payment_failure_code: Option<&'static str>,
    last_graduate_income_failure_code: Option<&'static str>,
    // The course-reserve catalogue's own deployment/parse answer is mapped by
    // the SDK from a stable code instead of from message text.
    last_reserves_failure_code: Option<&'static str>,
    // The study-room application's own envelope status and parse answer is
    // mapped by the SDK from a stable code instead of from message text.
    last_library_room_failure_code: Option<&'static str>,
    // The course-number query is the caller's argument, so its failures are
    // recorded here rather than inferred from the service hall's wording.
    last_course_score_failure_code: Option<&'static str>,
    // The venue arguments are the caller's input and the venue's own pages are
    // its own shape, so both are mapped from a stable code here rather than
    // from the recorded message text.
    last_sports_failure_code: Option<&'static str>,
    // The library's booking, reservation and cancellation paths have their own
    // account-bound boundary: a refused dispatch is unconfirmed rather than
    // failed, and a caller must be able to tell that from a read failure.
    last_library_failure_code: Option<&'static str>,
    /// The card write half's outcome code.
    ///
    /// `record_business_failure` only names an info and a library code, so a
    /// card state change needs its own field: without it the SDK layer could
    /// not tell a refused write from a write whose effect is unknown, and the
    /// two must not share an error code.
    last_campus_card_failure_code: Option<&'static str>,
    /// The dormitory password reset's own outcome code.
    ///
    /// The reset shares its mapped application with the electricity reads, but a
    /// state change must not be reported as a read failure: without its own field
    /// the SDK layer could not tell an unconfirmed password change from a failed
    /// electricity read, and the two must not share an error code.
    last_dorm_password_failure_code: Option<&'static str>,
    // One reservation read at a time is what makes a cancellation selector
    // meaningful, so the selectors, their account and their age are kept
    // together exactly as the INFO subscription rules are.
    library_reservation_selectors: HashMap<String, String>,
    library_reservation_owner: Option<String>,
    library_reservation_at: Option<std::time::Instant>,
    // The venue read is what makes a slot and a reservation selector
    // meaningful: the venue's own booking hash and booking identifier never
    // leave this Runtime, so a write names a row this Runtime returned and
    // nothing else.  The selectors, their account and their age are kept
    // together exactly as the library reservation rules are.
    sports_slot_selectors: HashMap<String, ConfirmedSportsSlot>,
    sports_slot_owner: Option<String>,
    sports_slot_at: Option<std::time::Instant>,
    sports_reservation_selectors: HashMap<String, String>,
    sports_reservation_owner: Option<String>,
    sports_reservation_at: Option<std::time::Instant>,
    // The contact number the venue itself reported for this account, kept only
    // as long as it describes the venue read that produced it.  It is the only
    // number a booking may carry, so a caller cannot make the venue call a
    // third party.
    sports_confirmed_phone: Option<String>,
    // The WebVPN/OAuth/Identity origin graph is part of the Rust runtime's
    // authenticated transport boundary. Production uses the current THU
    // deployment; loopback fixtures may inject a fully validated graph so
    // credential recovery is tested through the same bootstrap path rather
    // than by installing an already-authenticated flag.
    webvpn_identity_config: WebVpnIdentityConfig,
}

fn selected_info_subscription_rule<'a>(
    owner: Option<&str>,
    at: Option<std::time::Instant>,
    selectors: &'a HashMap<String, String>,
    username: &str,
    selector: &str,
) -> Option<&'a str> {
    subscription_rule_is_live(owner, at, username)
        .then(|| selectors.get(selector).map(String::as_str))
        .flatten()
}

/// Whether a selector one of this Runtime's own reads minted may still be used.
///
/// Two things make a selector dead: it was minted for a different account, or
/// the read that minted it has aged out.  Both are checked here rather than at
/// each call site so every selector family — the news subscriptions, the
/// library's seats and reservations, and the venue's slots and reservations —
/// answers the question the same way.
fn subscription_rule_is_live(
    owner: Option<&str>,
    at: Option<std::time::Instant>,
    username: &str,
) -> bool {
    owner == Some(username) && at.is_some_and(|at| at.elapsed() < Duration::from_secs(300))
}

/// Looks up a selector whose row carries more than the identifier.
///
/// The venue's slots are the one family whose value is a record rather than a
/// string, because an order body needs several facts from the same row.  The
/// owner and age rules are shared with the string-valued families.
fn selected_confirmed_slot<'a>(
    owner: Option<&str>,
    at: Option<std::time::Instant>,
    selectors: &'a HashMap<String, ConfirmedSportsSlot>,
    username: &str,
    selector: &str,
) -> Option<&'a ConfirmedSportsSlot> {
    subscription_rule_is_live(owner, at, username)
        .then(|| selectors.get(selector))
        .flatten()
}

/// Constructs the in-memory SDK runtime without initializing App logging,
/// restoring cookies, or touching App-owned storage.
pub(crate) fn create_sdk_runtime(
    cache_path: &Path,
    data_root: PathBuf,
    graduate: Option<bool>,
) -> Result<CampusRuntime, crate::error::Error> {
    let cache_root = data_root.clone();
    let mut runtime = CampusRuntime::new_with_stage_mode(
        AUTO_SEMESTER.to_owned(),
        graduate.unwrap_or(false),
        cache_path.to_string_lossy().into_owned(),
        false,
        graduate.is_none(),
        Some(data_root),
        Some(cache_root),
    )
    .map_err(|_| {
        crate::error::Error::new(
            crate::error::Service::Local,
            crate::error::ErrorCode::StorageUnavailable,
        )
    })?;
    runtime.sdk_card_password_interaction = true;
    Ok(runtime)
}

/// Constructs an SDK runtime whose Identity cookie snapshot and account
/// recovery authority use one app-managed file root, independently from ordinary
/// service caches. The recovery boundary restores cookies only as
/// `RestoredUnverified`; callers must explicitly reconcile them before any
/// service capability is granted.
pub(crate) fn create_sdk_runtime_with_identity_persistence(
    cache_path: &Path,
    data_root: PathBuf,
    cache_root: PathBuf,
) -> Result<CampusRuntime, crate::error::Error> {
    let mut runtime = CampusRuntime::new_with_stage_mode(
        AUTO_SEMESTER.to_owned(),
        false,
        cache_path.to_string_lossy().into_owned(),
        true,
        true,
        Some(data_root),
        Some(cache_root),
    )
    .map_err(|_| {
        crate::error::Error::new(
            crate::error::Service::Local,
            crate::error::ErrorCode::StorageUnavailable,
        )
    })?;
    runtime.sdk_card_password_interaction = true;
    runtime.sdk_identity_snapshot_once = true;
    runtime.self_service_account_username = None;
    runtime.self_service_account_owner = None;
    runtime.usereg_resume_allowed = false;
    Ok(runtime)
}

fn thos_compat_error(error: crate::error::Error) -> String {
    let message = match error.code() {
        crate::error::ErrorCode::SessionRequired => "请先完成统一认证后读取网上服务大厅待办",
        crate::error::ErrorCode::SessionExpired => "网上服务大厅会话已失效，请重新建立登录会话",
        crate::error::ErrorCode::InteractionRequired => {
            "请先完成当前身份验证后读取网上服务大厅待办"
        }
        crate::error::ErrorCode::AuthenticationRejected => "当前认证信息未被服务接受，请重新登录",
        crate::error::ErrorCode::InteractionInProgress => {
            "当前认证交互尚未完成，请稍后读取网上服务大厅待办"
        }
        crate::error::ErrorCode::ContextMismatch => "网上服务大厅账号会话未确认，请重新登录",
        crate::error::ErrorCode::NetworkUnavailable => "网上服务大厅网络连接失败，请稍后重试",
        crate::error::ErrorCode::InvalidResponse => "网上服务大厅待办数据格式未确认，请稍后重试",
        crate::error::ErrorCode::RedirectRefused => "网上服务大厅返回了未允许的地址，已停止读取",
        crate::error::ErrorCode::OutcomeUnconfirmed => {
            "网上服务大厅会话续接未确认，请重新建立登录会话"
        }
        crate::error::ErrorCode::CacheMiss => "网上服务大厅尚无可用缓存",
        crate::error::ErrorCode::NotAvailable => "网上服务大厅当前未开放该功能",
        crate::error::ErrorCode::ServiceUnavailable
        | crate::error::ErrorCode::RateLimited
        | crate::error::ErrorCode::InvalidInput
        | crate::error::ErrorCode::IncompleteResult
        | crate::error::ErrorCode::Unsupported
        | crate::error::ErrorCode::StorageUnavailable
        | crate::error::ErrorCode::Cancelled
        | crate::error::ErrorCode::Internal => "网上服务大厅未能完成待办查询，请稍后重试",
    };
    message.to_owned()
}

/// Creates a runtime configured for the current Tsinghua identity, learning,
/// and registrar deployments.
#[cfg_attr(feature = "ffi-bridge", frb)]
pub fn create_runtime(
    semester: String,
    graduate: bool,
    cache_path: String,
) -> Result<CampusRuntime, String> {
    crate::telemetry::init_app_logging();
    let mut runtime = CampusRuntime::new(semester, graduate, cache_path)?;
    runtime.sdk_card_password_interaction = true;
    // Keep the bridge signature unchanged. The opt-in batch runs on a single
    // owned Rust runtime before returning it to Flutter, never in a second
    // credential-reading test process. Consume the marker before dispatch.
    #[cfg(all(debug_assertions, target_os = "macos"))]
    if runtime.service_session_is_proven(ServiceId::Identity)
        && crate::live_validation::enabled()
        && crate::live_validation::take_request()
    {
        return std::thread::Builder::new()
            .name("thyou-backend-validation".to_owned())
            .spawn(move || {
                let executor = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| String::from("后端验证执行器不可用"))?;
                executor.block_on(async move {
                    let mut runtime = runtime;
                    let user = runtime
                        .coordinator
                        .registry()
                        .snapshot_for(ServiceId::Identity)
                        .user
                        .ok_or_else(|| String::from("统一认证会话缺少用户信息"))?;
                    if runtime.run_debug_live_validation(&user).await {
                        runtime.persist_resume_state(&user)?;
                    }
                    crate::session_persistence::record_resume_diagnostic_at(
                        &runtime.persistence_root,
                        "restored",
                    );
                    Ok(runtime)
                })
            })
            .map_err(|_| String::from("后端验证执行器不可用"))?
            .join()
            .map_err(|_| String::from("后端验证执行中断"))?;
    }
    Ok(runtime)
}

/// Infers the academic stage using the same student-id rule as the reference
/// THUInfo client. `Some(true)` means graduate, `Some(false)` means
/// undergraduate, and `None` means that the input is not a student id that
/// Rust can safely classify.
#[cfg_attr(feature = "ffi-bridge", frb)]
pub fn infer_academic_stage(username: String) -> Option<bool> {
    registrar_auth::academic_stage_from_student_id(username.trim())
        .map(|stage| stage == AcademicStage::Graduate)
}

/// A fresh backend-only runtime. Device metadata may be reused, never cookies
/// or authenticated flags. The returned runtime owns this login in memory.
#[cfg_attr(feature = "ffi-bridge", frb(ignore))]
pub fn create_backend_validation_runtime(
    semester: String,
    graduate: bool,
    device_cache_path: String,
) -> Result<CampusRuntime, String> {
    // This path must be stable across runs and independent of report output.
    // Persist only a random device identifier, never App cookies or credentials.
    let fingerprint = terminal_device::resolve(Path::new(&device_cache_path))?;
    let workspace = ValidationWorkspace::create(Path::new(&device_cache_path))?;
    let mut runtime = CampusRuntime::new_with_stage_mode(
        semester,
        graduate,
        workspace
            .root()
            .join("cache.json")
            .to_string_lossy()
            .into_owned(),
        false,
        true,
        Some(workspace.root().to_path_buf()),
        None,
    )?;
    runtime.validation_workspace = Some(workspace);
    runtime.fingerprint = fingerprint;
    runtime.terminal_interactive_auth = true;
    Ok(runtime)
}

/// Execute an explicitly selected, deduplicated read-only batch in the same
/// fresh runtime. The file contains fixed diagnostics only, never session data.
#[cfg_attr(feature = "ffi-bridge", frb(ignore))]
pub async fn run_backend_validation_batch(
    runtime: &mut CampusRuntime,
    cases: String,
    ledger_path: String,
) -> Result<String, String> {
    if runtime.persist_sessions {
        return Err("standalone_validation_requires_fresh_runtime".into());
    }
    let path = PathBuf::from(ledger_path);
    if !path.is_absolute() {
        return Err("standalone_validation_requires_absolute_ledger_path".into());
    }
    let mut ledger = crate::live_validation::load_at(path).map_err(str::to_owned)?;
    ledger.select_cases(&cases).map_err(str::to_owned)?;
    // Check report persistence before issuing any request.
    crate::live_validation::save(&ledger)?;
    if !runtime.service_session_is_proven(ServiceId::Identity) {
        return Err("standalone_validation_requires_fresh_login".into());
    }
    let user = runtime
        .coordinator
        .registry()
        .snapshot_for(ServiceId::Identity)
        .user
        .ok_or_else(|| "standalone_identity_missing".to_owned())?;
    runtime.run_debug_live_cases(&user, &mut ledger).await;
    crate::live_validation::save(&ledger)?;
    serde_json::to_string(&ledger).map_err(|_| "standalone_report_encoding_failed".into())
}

fn library_room_identity_handoff_needed(established_pid: Option<&str>, username: &str) -> bool {
    established_pid != Some(username)
}

#[cfg_attr(feature = "ffi-bridge", frb)]
impl CampusRuntime {
    fn new(semester: String, graduate: bool, cache_path: String) -> Result<Self, String> {
        Self::new_with_stage_mode(semester, graduate, cache_path, true, true, None, None)
    }

    fn new_with_persistence(
        semester: String,
        graduate: bool,
        cache_path: String,
        persist_sessions: bool,
    ) -> Result<Self, String> {
        // Existing loopback fixtures use this constructor to pin a stage and
        // exercise one protocol profile in isolation. Production constructors
        // use the auto variant below.
        Self::new_with_stage_mode(
            semester,
            graduate,
            cache_path,
            persist_sessions,
            false,
            None,
            None,
        )
    }

    fn new_auto_with_persistence(
        semester: String,
        graduate: bool,
        cache_path: String,
        persist_sessions: bool,
    ) -> Result<Self, String> {
        Self::new_with_stage_mode(
            semester,
            graduate,
            cache_path,
            persist_sessions,
            true,
            None,
            None,
        )
    }

    fn new_with_stage_mode(
        semester: String,
        graduate: bool,
        cache_path: String,
        persist_sessions: bool,
        stage_auto_detection: bool,
        persistence_root: Option<PathBuf>,
        service_cache_root: Option<PathBuf>,
    ) -> Result<Self, String> {
        if semester.trim().is_empty()
            || semester.contains(['/', '?', '#'])
            || semester.chars().any(char::is_control)
        {
            return Err(String::from("学期配置无效"));
        }

        let webvpn_identity_config = WebVpnIdentityConfig::current();

        let second_auth = SecondAuthProfile::new(
            "/b/doubleAuth/login",
            "type",
            "action",
            vec![
                SecondAuthMethod::Wechat,
                SecondAuthMethod::Sms,
                SecondAuthMethod::Mobile,
                SecondAuthMethod::Totp,
            ],
            SecondAuthActions::new(
                Some(SecondAuthAction::FindApproaches),
                Some(SecondAuthAction::SendCode),
                Some(SecondAuthAction::VerifyCode),
                Some(SecondAuthAction::VerifyTotpCode),
            ),
        );
        let profile = IdentityLoginProfile::new(
            IDENTITY_APP_ID,
            "/do/off/ui/auth/login/form/{appId}/0",
            LoginFormProfile::new(
                "/do/off/ui/auth/login/check",
                FormEncoding::UrlEncoded,
                LoginFormFields::common(),
            ),
            second_auth,
        );
        let identity_config = IdentityClientConfig::new(
            webvpn_identity_config.identity_origin().to_string(),
            profile,
        )
        .and_then(|config| config.with_anchor_ticket_origins([LEARN_DIRECT_ORIGIN]))
        .and_then(|config| {
            config
                .with_cookie_backed_handoff_route(
                    webvpn_identity_config.webvpn_origin().to_string(),
                    // WebVPN uses `/login` as both the public OAuth entry
                    // and the post-authentication callback.  After the
                    // identity callback it may return a ticketless 200
                    // on this path before the shared Cookie session is
                    // usable by INFO/Learn.  Keep each route explicit;
                    // the INFO mapping is also a valid terminal-service
                    // continuation returned by the OAuth broker.
                    ["/", "/login", INFO_TARGET_PREFIX],
                )
                .and_then(|config| {
                    config.with_cookie_backed_handoff_route(
                        webvpn_identity_config.oauth_origin().to_string(),
                        // The current public clients use both the newer
                        // /thu-oauth/ callback and the OAuth broker's
                        // legacy /lb-auth/lbredirect handoff.  The latter
                        // is the callback emitted by the service login
                        // success page after second-factor verification.
                        // It carries routing parameters, not a service
                        // ticket, so it must be followed with the same
                        // Cookie jar and then proven by the downstream
                        // handoff.
                        ["/thu-oauth/", "/lb-auth/"],
                    )
                })
        })
        .map_err(|error| public_error(error.to_string()))?;
        let client = IdentityClient::new(identity_config)
            .map_err(|error| public_error(error.to_string()))?;
        let execution = IdentityExecutionClient::new(client, DEFAULT_USER_AGENT)
            .map_err(|error| public_error(error.to_string()))?;

        // Resolve account persistence and service-cache roots explicitly.
        // Older/compatibility constructors derive both from one application
        // root; the public SDK may give service caches their own private root
        // while Identity recovery authority remains separately scoped.
        // Unavailable configured directories are startup errors, never a
        // silent fallback to an unrelated OS temp location.
        let persistence_root = match persistence_root {
            Some(root) => root,
            None => crate::session_persistence::application_data_dir()?,
        };
        let cache_root = service_cache_root.as_deref().unwrap_or(&persistence_root);
        let cache_path = if persist_sessions {
            resolve_persistent_cache_path(&cache_path, cache_root)?
        } else {
            resolve_cache_path(&cache_path, cache_root)
        };
        // A persisted trusted-device identifier is only a record of what this
        // installation used previously.  It is never the source of the
        // current wire credential: resolve the current private device record
        // first, then accept persisted session material only when it belongs
        // to that same device.  Fixture-only runtimes retain their historical
        // in-memory fallback because they do not persist sessions.
        let fingerprint = if persist_sessions {
            terminal_device::resolve_persistent(&cache_path)?
        } else {
            resolve_fingerprint(&cache_path)
        };

        let mut resume_storage_warning = None;
        let (recovery_lease, resume_snapshot, resume_account_metadata) = if persist_sessions {
            match crate::session_persistence::load_authorized_state(&persistence_root) {
                Ok(state) => state,
                Err(_) => {
                    resume_storage_warning = Some(
                        "THUdo 本地恢复文件暂时不可读，自动续接已暂停，请检查应用数据目录权限"
                            .to_owned(),
                    );
                    (None, None, None)
                }
            }
        } else {
            (None, None, None)
        };
        let resume_snapshot = match resume_snapshot {
            Some(snapshot) if snapshot.device_fingerprint() != Some(fingerprint.as_str()) => {
                // A Cookie snapshot is authentication material.  A missing
                // or foreign device binding is not a recoverable legacy
                // format; discard only the snapshot and keep separately
                // validated account metadata available for an explicit
                // private-vault recovery.
                if let Some(lease) = &recovery_lease {
                    let _ = lease.with_current(|| {
                        crate::session_persistence::clear_session_at_root(&persistence_root)
                    });
                }
                crate::session_persistence::record_resume_diagnostic_at(
                    &persistence_root,
                    "rejected",
                );
                None
            }
            Some(snapshot) => match snapshot.cookie_store().and_then(|bytes| {
                let restored = execution.transport().cookie_jar().restore_bytes(&bytes)?;
                if restored == 0 {
                    return Err(String::from("resume session has no live cookies"));
                }
                Ok(())
            }) {
                Ok(()) => Some(snapshot),
                Err(_) => {
                    // A corrupt/expired Cookie snapshot must not delete the
                    // separate account metadata that can locate an explicit
                    // private-vault opt-in for one recovery attempt.
                    if let Some(lease) = &recovery_lease {
                        let _ = lease.with_current(|| {
                            crate::session_persistence::clear_session_at_root(&persistence_root)
                        });
                    }
                    crate::session_persistence::record_resume_diagnostic_at(
                        &persistence_root,
                        "rejected",
                    );
                    None
                }
            },
            None => {
                if persist_sessions {
                    crate::session_persistence::record_resume_diagnostic_at(
                        &persistence_root,
                        "none",
                    );
                }
                None
            }
        };
        let (resume_account_metadata, metadata_rejected) = match resume_account_metadata {
            Some(metadata) if metadata.device_fingerprint() == Some(fingerprint.as_str()) => {
                (Some(metadata), false)
            }
            Some(_) => {
                // Account metadata is not an authentication proof, but it can
                // select a durable cache and a private-vault account.  A record
                // from another device must not be allowed to do either.
                if let Some(lease) = &recovery_lease {
                    let _ = lease.with_current(|| {
                        crate::session_persistence::clear_account_metadata_at_root(
                            &persistence_root,
                        )
                    });
                }
                crate::session_persistence::record_resume_diagnostic_at(
                    &persistence_root,
                    "rejected",
                );
                (None, true)
            }
            None => (None, false),
        };
        let (resume_snapshot, resume_account_metadata) = if resume_storage_warning.is_some() {
            // A storage/lock error is different from an expired or corrupt
            // record.  Do not silently pair whichever file happened to be
            // readable with a missing counterpart, and do not delete files
            // while the directory is unavailable.  The Runtime can still
            // expose a safe signed-out/cache shell, but status carries a
            // stable actionable warning and a later explicit retry can be
            // attempted after the local boundary is repaired.
            (None, None)
        } else if metadata_rejected {
            // Do not let a valid-looking snapshot become the fallback when a
            // co-located account context was explicitly rejected.  The two
            // records form one recovery boundary and an inconsistency is
            // fail-closed.
            if resume_snapshot.is_some() {
                if let Some(lease) = &recovery_lease {
                    let _ = lease.with_current(|| {
                        crate::session_persistence::clear_session_at_root(&persistence_root)
                    });
                }
            }
            (None, None)
        } else {
            match (resume_snapshot, resume_account_metadata) {
                (Some(snapshot), Some(metadata)) if snapshot.username == metadata.username => {
                    (Some(snapshot), Some(metadata))
                }
                (Some(_), Some(metadata)) => {
                    // A valid Cookie snapshot paired with a different account
                    // context is ambiguous after an account switch or partial
                    // write.  Keep only the current-device metadata so an
                    // explicitly saved private credential can still recover that
                    // account; never expose the snapshot account to cache reads.
                    if let Some(lease) = &recovery_lease {
                        let _ = lease.with_current(|| {
                            crate::session_persistence::clear_session_at_root(&persistence_root)
                        });
                    }
                    crate::session_persistence::record_resume_diagnostic_at(
                        &persistence_root,
                        "rejected",
                    );
                    (None, Some(metadata))
                }
                (snapshot, metadata) => (snapshot, metadata),
            }
        };
        let restored_session = resume_snapshot.is_some();

        let mut runtime = Self {
            identity: IdentitySessionOrchestrator::new(execution),
            coordinator: SessionCoordinator::new(),
            resolver: None,
            learn_source: None,
            grades_source: None,
            info_adapter: None,
            info_roaming_url: None,
            thos: thos_runtime::ThosRuntimeState::default(),
            info_news_links: HashMap::new(),
            info_news_link_owner: None,
            info_news_link_generation: 0,
            info_subscription_selectors: HashMap::new(),
            info_subscription_owner: None,
            info_subscription_at: None,
            info_news_dispatched_subscriptions: HashSet::new(),
            info_news_favorite_write_epoch: None,
            library_adapter: None,
            library_area_tree_prefetch: None,
            library_root_ids: HashSet::new(),
            library_floor_ids: HashSet::new(),
            library_seat_section_ids: HashSet::new(),
            library_seat_hierarchy_active: false,
            library_confirmed_seat_windows: HashMap::new(),
            library_confirmed_seats: HashMap::new(),
            library_section_ids: HashSet::new(),
            classroom_adapter: None,
            classroom_buildings: None,
            classroom_cached_directory: None,
            electricity_adapter: None,
            electricity_proof: None,
            electricity_remainder_prefetch: None,
            physical_exam_adapter: None,
            physical_exam_proof: None,
            program_adapter: None,
            program_proof: None,
            assessment_adapter: None,
            assessment_proof: None,
            pending_assessment_form: None,
            invoice_adapter: None,
            invoice_proof: None,
            bank_payment_adapter: None,
            bank_payment_proof: None,
            graduate_income_adapter: None,
            graduate_income_proof: None,
            sports_adapter: None,
            sports_proof: None,
            reserves_adapter: None,
            reserves_proof: None,
            library_room_adapter: None,
            library_room_proof: None,
            library_room_account_pid: None,
            card_client: None,
            card_session: None,
            card_auth_attempted: false,
            terminal_interactive_auth: false,
            sdk_card_password_interaction: false,
            validation_workspace: None,
            pending_card_password: None,
            usereg_adapter: None,
            usereg_pending: None,
            login_services: login_services::LoginServicesState::default(),
            self_service_account_username: None,
            self_service_account_owner: None,
            usereg_resume_allowed: false,
            usereg_devices: Vec::new(),
            usereg_devices_generation: 0,
            tunet_connection_target: None,
            primary_password: None,
            trust_device_requested: false,
            persist_sessions,
            sdk_identity_snapshot_once: false,
            identity_snapshot_written: false,
            credential_store_root: persistence_root.clone(),
            persistence_root,
            recovery_lease,
            portal_bootstrapped: false,
            current_recovery_portal_proof: CurrentRecoveryPortalProof::None,
            service_refresh_depth: 0,
            portal_failure: None,
            registrar_handoff_failure: None,
            registrar_grade_handoff_failure: None,
            service_second_factor: None,
            portal_csrf: None,
            live_validation_finished: false,
            restored_session,
            resume_attempt: ResumeAttemptState::Ready,
            resume_account_metadata,
            automatic_refresh_attempted: HashSet::new(),
            automatic_refresh_results: HashMap::new(),
            recovery: RecoveryLifecycle::default(),
            semester: semester.clone(),
            semester_config: semester,
            semester_first_day: None,
            semester_last_day: None,
            semester_schedule_snapshot: None,
            learn_course_ids: Vec::new(),
            learn_course_records: None,
            learn_homework: learn_homework_runtime::HomeworkRuntimeState::default(),
            stage_preference: if graduate {
                AcademicStage::Graduate
            } else {
                AcademicStage::Undergraduate
            },
            stage: if graduate {
                AcademicStage::Graduate
            } else {
                AcademicStage::Undergraduate
            },
            stage_auto_detection,
            stage_selection_explicit: false,
            stage_detected: !stage_auto_detection,
            cache_path,
            fingerprint,
            trusted_device_status: None,
            credential_storage_warning: resume_storage_warning,
            remember_credentials: false,
            credentials_persisted: false,
            private_credential_attempted: false,
            credential_username: None,
            credential_recovery_attempted: false,
            recovery_only_pending_second_factor: false,
            portal_password_required: false,
            last_error: None,
            last_info_failure_code: None,
            last_usereg_failure_code: None,
            last_assessment_failure_code: None,
            last_invoice_failure_code: None,
            last_bank_payment_failure_code: None,
            last_graduate_income_failure_code: None,
            last_reserves_failure_code: None,
            last_library_room_failure_code: None,
            last_course_score_failure_code: None,
            last_sports_failure_code: None,
            last_library_failure_code: None,
            last_campus_card_failure_code: None,
            last_dorm_password_failure_code: None,
            library_reservation_selectors: HashMap::new(),
            library_reservation_owner: None,
            library_reservation_at: None,
            sports_slot_selectors: HashMap::new(),
            sports_slot_owner: None,
            sports_slot_at: None,
            sports_reservation_selectors: HashMap::new(),
            sports_reservation_owner: None,
            sports_reservation_at: None,
            sports_confirmed_phone: None,
            webvpn_identity_config,
        };

        if let Some(metadata) = runtime.resume_account_metadata.as_ref() {
            runtime.self_service_account_username = metadata.self_service_username.clone();
            runtime.self_service_account_owner = metadata
                .self_service_username
                .as_ref()
                .map(|_| metadata.username.clone());
            runtime.usereg_resume_allowed =
                restored_session && metadata.self_service_resume_allowed;
            runtime.remember_credentials = metadata.credentials_saved;
            runtime.credentials_persisted = metadata.credentials_saved;
            runtime.credential_username = metadata
                .credentials_saved
                .then(|| metadata.username.clone());
            if let Some(stage) = metadata.academic_stage {
                runtime.stage = stage;
                runtime.stage_detected = true;
                runtime.stage_selection_explicit = metadata.stage_selection_explicit;
            }
        }

        if let Some(snapshot) = resume_snapshot {
            // The persisted flag is only a historical navigation checkpoint.
            // A new Runtime must prove the portal again with its current
            // Cookie jar; the checkpoint cannot stand in for this process's
            // CSRF/account-bound service evidence.
            runtime.portal_bootstrapped = false;
            runtime.portal_csrf = None;
            let user = UserIdentity {
                username: snapshot.username.clone(),
                display_name: None,
            };
            runtime.apply_reference_academic_stage(&user);
            let restored = runtime
                .coordinator
                .begin_authentication(ServiceId::Identity)
                .and_then(|_| {
                    runtime.coordinator.mark_authenticated(
                        ServiceId::Identity,
                        user,
                        None,
                        None,
                        Some(snapshot.expires_at()),
                    )
                })
                .is_ok();
            if !restored {
                let _ =
                    crate::session_persistence::clear_session_at_root(&runtime.persistence_root);
                let _ = runtime.identity.reset_transport(DEFAULT_USER_AGENT);
                crate::session_persistence::record_resume_diagnostic_at(
                    &runtime.persistence_root,
                    "rejected",
                );
            } else {
                crate::session_persistence::record_resume_diagnostic_at(
                    &runtime.persistence_root,
                    "restored",
                );
            }
        }

        Ok(runtime)
    }

    pub(crate) fn resolved_academic_stage(&self) -> Option<AcademicStage> {
        self.stage_detected.then_some(self.stage)
    }

    /// A selected stage is sufficient to choose an account-scoped durable
    /// cache, but it is not sufficient to claim that the live Registrar
    /// service has proved that stage.  This distinction keeps the LoginPage's
    /// manual override useful during offline reads without weakening the
    /// stage-specific calendar proof required by live service capabilities.
    fn stage_context_available_for_cache(&self) -> bool {
        self.stage_detected || self.stage_selection_explicit || !self.stage_auto_detection
    }

    pub fn status(&self) -> CampusRuntimeStatusDto {
        if self.persist_sessions
            && self
                .recovery_lease
                .as_ref()
                .is_some_and(|lease| lease.check_current().is_ok_and(|current| !current))
        {
            return CampusRuntimeStatusDto {
                state: "signed_out".to_owned(),
                username: None,
                second_factor_methods: Vec::new(),
                masked_phone: None,
                overview_available: false,
                trusted_device_status: None,
                automatic_recovery_enabled: false,
                error: Some("登录会话已退出或被其他窗口替换，请重新登录".to_owned()),
            };
        }
        let snapshot = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        let status_username = snapshot
            .user
            .as_ref()
            .map(|user| user.username.clone())
            .or_else(|| {
                self.resume_account_metadata
                    .as_ref()
                    .map(|metadata| metadata.username.clone())
            });
        let automatic_recovery_enabled = self.credentials_persisted
            && self
                .credential_username
                .as_deref()
                .is_some_and(|username| status_username.as_deref() == Some(username));
        // Status reads are immutable and do not eagerly mutate the registry.
        // Apply the same expiry predicate as request guards.  A restored
        // Cookie snapshot is shown as a recoverable authenticated shell while
        // its portal proof is pending, but it is deliberately not treated as
        // live authentication by any network read.
        let restored_identity_pending = self.restored_session
            && snapshot.state == ServiceSessionState::Authenticated
            && snapshot.user.is_some();
        let primary_challenge_current = snapshot.state == ServiceSessionState::RequiresSecondFactor
            && snapshot.second_factor.as_ref().is_some_and(|challenge| {
                !challenge.methods.is_empty()
                    && challenge
                        .expires_at
                        .is_none_or(|expiry| expiry > Utc::now())
            })
            && snapshot.expires_at.is_none_or(|expiry| expiry > Utc::now());
        // Account metadata is deliberately not an authentication proof, but
        // it is enough to keep an account-scoped cache shell alive after a
        // Cookie snapshot has expired or was removed.  Project that boundary
        // as `expired` rather than `signed_out` so Flutter can expose the
        // verified cache while keeping every live reader behind the normal
        // Identity proof check.  Explicit logout clears the metadata, so it
        // cannot accidentally reopen a previous account's cache.
        let cache_context_pending = snapshot.state == ServiceSessionState::Anonymous
            && self.resume_account_metadata.is_some();
        let identity_state = if self.recovery.login_required
            || (snapshot.state == ServiceSessionState::Authenticated
                && !self.service_session_is_proven(ServiceId::Identity)
                && !restored_identity_pending)
            || (snapshot.state == ServiceSessionState::RequiresSecondFactor
                && !primary_challenge_current)
            || cache_context_pending
        {
            ServiceSessionState::Expired
        } else {
            snapshot.state
        };
        // The existing bridge exposes one interactive challenge at a time.
        // A downstream application can require 2FA while Identity itself is
        // already proven. Project that pending interaction without changing
        // the registry or throwing away independent service capabilities.
        let service_challenge = self.current_service_second_factor();
        let challenge = snapshot
            .second_factor
            .as_ref()
            .filter(|_| primary_challenge_current)
            .or_else(|| service_challenge.map(|pending| &pending.challenge));
        let waiting_for_service =
            snapshot.state == ServiceSessionState::Authenticated && service_challenge.is_some();
        let (methods, masked_phone) = challenge
            .map(|challenge| {
                (
                    challenge
                        .methods
                        .iter()
                        .map(second_factor_method_name)
                        .map(String::from)
                        .collect(),
                    challenge.masked_phone.clone(),
                )
            })
            .unwrap_or_default();
        CampusRuntimeStatusDto {
            state: if waiting_for_service {
                "requires_second_factor".to_owned()
            } else {
                session_state_name(identity_state).to_owned()
            },
            username: status_username,
            second_factor_methods: methods,
            masked_phone,
            // Either independently proven source can supply a partial
            // overview. Missing sections are reported by Rust, never filled
            // with demo data or queried without their own service proof.
            overview_available: identity_state == ServiceSessionState::Authenticated
                && !waiting_for_service
                && (self.service_session_is_proven(ServiceId::Learn)
                    || self.service_session_is_proven(ServiceId::Registrar)),
            trusted_device_status: self
                .identity
                .trusted_device_registration_status()
                .map(|status| trusted_device_status_name(status).to_owned())
                .or_else(|| self.trusted_device_status.clone()),
            automatic_recovery_enabled,
            error: self
                .recovery
                .login_reason
                .map(str::to_owned)
                .or_else(|| self.last_error.clone())
                .or_else(|| self.credential_storage_warning.clone()),
        }
    }

    /// Returns the independent Identity and SelfService account states.
    ///
    /// This Rust SDK view deliberately omits TUNet. Local portal connectivity
    /// is observed and operated through `network`; it does not create a third
    /// persistent authentication account.
    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub fn auth_status(&self) -> crate::auth::AuthStatus {
        use crate::auth::{AccountAuthState, AccountAuthStatus, AuthDomain};

        let account_status = |domain, service| {
            let snapshot = self.coordinator.registry().snapshot_for(service);
            let username = snapshot
                .user
                .map(|user| user.username)
                .or_else(|| match domain {
                    AuthDomain::Identity => self
                        .resume_account_metadata
                        .as_ref()
                        .map(|metadata| metadata.username.clone()),
                    AuthDomain::SelfService => self.self_service_account_username.clone(),
                });
            let recovery_authority_current = !self.persist_sessions
                || self
                    .recovery_lease
                    .as_ref()
                    .is_some_and(|lease| lease.is_current());
            let state = if !recovery_authority_current {
                AccountAuthState::Expired
            } else {
                match snapshot.state {
                    ServiceSessionState::Anonymous
                        if domain == AuthDomain::SelfService && self.usereg_resume_allowed =>
                    {
                        AccountAuthState::RestoredUnverified
                    }
                    ServiceSessionState::Anonymous if username.is_some() => {
                        AccountAuthState::Expired
                    }
                    ServiceSessionState::Anonymous => AccountAuthState::SignedOut,
                    ServiceSessionState::Authenticating
                        if domain == AuthDomain::SelfService && self.usereg_pending.is_some() =>
                    {
                        AccountAuthState::NeedsInteraction
                    }
                    ServiceSessionState::Authenticating => AccountAuthState::Authenticating,
                    ServiceSessionState::RequiresSecondFactor => AccountAuthState::NeedsInteraction,
                    ServiceSessionState::Expired => AccountAuthState::Expired,
                    ServiceSessionState::Authenticated
                        if domain == AuthDomain::Identity && self.restored_session =>
                    {
                        AccountAuthState::RestoredUnverified
                    }
                    ServiceSessionState::Authenticated
                        if self.service_session_is_proven(service) =>
                    {
                        AccountAuthState::Authenticated
                    }
                    ServiceSessionState::Authenticated => AccountAuthState::Expired,
                }
            };
            AccountAuthStatus::new(domain, username, state)
        };

        crate::auth::AuthStatus::new(
            account_status(AuthDomain::Identity, ServiceId::Identity),
            account_status(AuthDomain::SelfService, ServiceId::Usereg),
        )
    }

    /// Projects the same authoritative account slots used by the public SDK.
    /// This does not open a session or make an HTTP request.
    pub fn account_sessions(&self) -> CampusAccountSessionsDto {
        use crate::auth::AccountAuthState;
        let auth = self.auth_status();
        let account = auth.self_service();
        let state_name = |state| match state {
            AccountAuthState::SignedOut => "signed_out",
            AccountAuthState::RestoredUnverified => "restored_unverified",
            AccountAuthState::Authenticating => "authenticating",
            AccountAuthState::NeedsInteraction => "needs_interaction",
            AccountAuthState::Authenticated => "authenticated",
            AccountAuthState::Expired => "expired",
        };
        // The navigation status can keep a cached authenticated shell while
        // restoring cookies. Account management must display the SDK's live
        // proof state, including restored-but-unverified, instead.
        let mut identity = self.status();
        identity.state = state_name(auth.identity().state()).to_owned();
        identity.username = auth.identity().username().map(str::to_owned);
        if auth.identity().state() != AccountAuthState::Authenticated {
            identity.overview_available = false;
        }
        CampusAccountSessionsDto {
            identity,
            self_service: CampusAccountSessionDto {
                state: state_name(account.state()).to_owned(),
                username: account.username().map(str::to_owned),
                requires_identity: auth.identity().state() != AccountAuthState::Authenticated,
            },
        }
    }

    pub fn logout_usereg(&mut self) -> CampusAccountSessionsDto {
        self.logout_self_service();
        self.account_sessions()
    }

    pub fn logout_campus_account(&mut self) -> Result<CampusRuntimeStatusDto, String> {
        self.logout_identity()?;
        Ok(self.status())
    }

    /// Reports only the presence of the current card-specific password
    /// challenge. Its account, public key and one-shot context stay in Rust.
    pub fn campus_card_password_pending(&self) -> bool {
        self.has_campus_card_password_challenge()
    }

    pub fn cancel_campus_card_password(&mut self) {
        self.cancel_campus_card_password_challenge();
    }

    pub async fn complete_campus_card_password(
        &mut self,
        password: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        self.submit_campus_card_password(zeroize::Zeroizing::new(password))
            .await?;
        self.advance_login_services().await;
        Ok(self.status())
    }

    /// Logs out only the network self-service account and invalidates its
    /// pending captcha and device targets. Identity and its shared access
    /// transport remain available for other services.
    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub fn logout_self_service(&mut self) -> crate::auth::AuthStatus {
        self.self_service_account_username = None;
        self.self_service_account_owner = None;
        self.invalidate_service_session(ServiceId::Usereg);
        self.persist_self_service_selection();
        self.auth_status()
    }

    /// Logs out Identity and its derived service proofs. The last proved
    /// SelfService account remains selected but becomes expired because its
    /// shared Identity/WebVPN access route has been closed.
    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub fn logout_identity(&mut self) -> Result<crate::auth::AuthStatus, String> {
        let self_service_username = self.self_service_account_username.clone();
        self.logout()?;
        self.self_service_account_username = self_service_username;
        Ok(self.auth_status())
    }

    /// Revalidates a session restored from the private Cookie snapshot without
    /// eagerly opening every downstream service.  A persisted Identity flag is
    /// deliberately not enough to authorize a service: portal CSRF and account
    /// binding are reacquired here, while Learn CSRF/semester data and
    /// Registrar calendar proof are established by the first read that needs
    /// them.  This keeps startup hydration cheap and lets validated Rust-owned
    /// caches render before a one-time service handoff is attempted.
    ///
    /// The method is intentionally idempotent for one Runtime.  Recoverable
    /// network/parser failures return an authenticated status with a stable
    /// partial-recovery message so the caller can keep using any service that
    /// was independently proven and explicitly retry only that service later.
    pub fn session_recovery_retry_seconds(&self) -> Option<u32> {
        self.recovery_retry_delay()
    }

    /// No retry deadline is not a request for a new password. In particular,
    /// parser failures and unconfirmed callbacks retain the account context.
    pub fn session_recovery_requires_login(&self) -> bool {
        let status = self.status();
        self.recovery.login_required
            || (status.state == "expired"
                && !status.automatic_recovery_enabled
                && !self.recovery.identity_cookie_probe_pending
                && self.recovery_retry_delay().is_none())
    }

    /// Reconcile the current session at startup or foreground. Each pending
    /// probe is bounded by Rust deadlines and consuming-dispatch guards.
    pub async fn resume_restored_session(&mut self) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("identity", "resume_restored_session", async {
            // The macOS debug live-validation batch runs inside this same
            // Runtime. Once it has finished, startup hydration must remain a
            // status-only no-op; returning the validation pause as an FFI
            // error would make Flutter's runtime provider show a login error
            // even though the authenticated session is still available for
            // the explicitly controlled validation flow.
            if self.live_validation_finished {
                return Ok(self.status());
            }
            self.allow_live_operation()?;
            self.reopen_safe_login_probe_if_due();
            // The high-level foreground entry must enforce the same owner
            // agreement as business readers before any Cookie/credential I/O.
            self.cache_user_for_read()?;
            let local = self.status();
            if self.recovery.login_required
                || matches!(
                    local.state.as_str(),
                    "requires_second_factor" | "authenticating"
                )
                || self.login_probe_is_cooling_down()
            {
                return Ok(local);
            }
            if self.recovery.identity_cookie_probe_pending {
                let _ = self.confirm_identity_cookies_after_handoff().await;
                return Ok(self.status());
            }
            // A later expiry is a new recovery cycle, not the consumed
            // startup attempt. Validate current cookies before opening any
            // saved credential. Anonymous metadata still uses startup below.
            let identity_state = self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .state;
            if !self.restored_session
                && !self.service_session_is_proven(ServiceId::Identity)
                && matches!(
                    identity_state,
                    ServiceSessionState::Authenticated | ServiceSessionState::Expired
                )
            {
                if let Err(error) = self.refresh_identity_after_expiry().await {
                    self.last_error = Some(if error == reference_recovery::RETRY_NOTICE {
                        error
                    } else {
                        public_error(error)
                    });
                }
                return Ok(self.status());
            }
            if !self.persist_sessions
                || (!self.restored_session && self.resume_account_metadata.is_none())
                || self.resume_attempt == ResumeAttemptState::Consumed
            {
                return Ok(self.status());
            }
            // Claim the gate before any network or credential I/O.  If the
            // operation crosses an authentication/handoff boundary, every
            // later call in this Runtime must observe `Consumed`.  Only
            // explicitly classified local-storage failures release it below.
            self.resume_attempt = ResumeAttemptState::Consumed;

            let user = match self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
            {
                Some(user) => user,
                None => {
                    let Some(metadata) = self.resume_account_metadata.clone() else {
                        self.last_error = Some("本地会话缺少账号信息，请重新登录".to_owned());
                        return Ok(self.status());
                    };
                    let user = UserIdentity {
                        username: metadata.username.clone(),
                        display_name: None,
                    };
                    // An expired/missing Cookie snapshot is not an authenticated
                    // Identity session.  Only metadata created after an explicit
                    // remember-credentials opt-in may locate one private-vault record
                    // for a fresh primary login; otherwise remain signed out.
                    if metadata.credentials_saved {
                        match Box::pin(
                            self.recover_restored_session_with_private_credential(&user, true),
                        )
                        .await
                        {
                            Ok(Some(status)) => return Ok(status),
                            Ok(None) => {}
                            Err(error) => {
                                // A classified recovery failure is a usable
                                // Runtime state, not a reason to make the
                                // Flutter provider fail during construction.
                                // Keep the account-bound cache shell and let
                                // the user explicitly retry from the login
                                // boundary. `public_error` strips protocol
                                // details before the status crosses the
                                // bridge.
                                self.last_error =
                                    Some(if error == reference_recovery::RETRY_NOTICE {
                                        error
                                    } else {
                                        public_error(error)
                                    });
                                return Ok(self.status());
                            }
                        }
                    }
                    self.last_error = Some("本地会话已过期，请重新登录".to_owned());
                    return Ok(self.status());
                }
            };
            if !self.service_session_is_proven(ServiceId::Identity) && !self.restored_session {
                self.last_error = Some("本地会话已过期，请重新登录".to_owned());
                return Ok(self.status());
            }
            self.apply_reference_academic_stage(&user);

            let witness = self.identity.transport().replay_fence();
            if let Err(reason) = self.ensure_portal_bootstrap(&user).await {
                if lifecycle::transient_proof_failure(&reason)
                    && witness.permits_probe_retry(self.identity.transport())
                {
                    self.recovery.resume_retry_at =
                        Some(std::time::Instant::now() + Duration::from_secs(60));
                }
                // A carried Cookie is allowed to fail once. If the probe
                // classified the failure as an actual credential boundary,
                // use the user's explicitly stored private credential for
                // one fresh primary login. Network/parser failures never take
                // this branch and therefore cannot cause an unsolicited POST.
                if self.portal_password_required {
                    match Box::pin(
                        self.recover_restored_session_with_private_credential(&user, true),
                    )
                    .await
                    {
                        Ok(Some(status)) => return Ok(status),
                        Ok(None) => {}
                        Err(error) => {
                            self.last_error = Some(if error == reference_recovery::RETRY_NOTICE {
                                error
                            } else {
                                public_error(error)
                            });
                            return Ok(self.status());
                        }
                    }
                }
                self.last_error = Some(public_error(reason));
                return Ok(self.status());
            }

            if self.service_session_is_proven(ServiceId::Identity) {
                if let Err(error) = self.persist_resume_state(&user) {
                    self.last_error = Some(if error == reference_recovery::RETRY_NOTICE {
                        error
                    } else {
                        public_error(error)
                    });
                    return Ok(self.status());
                }
            }
            self.finish_primary_recovery_cycle();
            self.last_error = None;
            crate::session_persistence::record_resume_diagnostic_at(
                &self.persistence_root,
                "resumed",
            );
            Ok(self.status())
        })
        .await
    }

    /// Attempts one saved primary login after a restored or live Cookie
    /// failed an authenticated portal probe. The private vault is queried
    /// only after the probe classifies an actual credential boundary; absent
    /// or unusable storage simply leaves the user at the normal login screen.
    async fn recover_restored_session_with_private_credential(
        &mut self,
        user: &UserIdentity,
        bootstrap_portal: bool,
    ) -> Result<Option<CampusRuntimeStatusDto>, String> {
        if self.persist_sessions {
            self.check_recovery_authority()?;
        }
        if self.recovery.login_required || self.credential_recovery_attempted {
            return Ok(None);
        }
        let credentials_were_explicitly_saved = (self.remember_credentials
            && self.credential_username.as_deref() == Some(user.username.as_str()))
            || self
                .resume_account_metadata
                .as_ref()
                .is_some_and(|metadata| {
                    metadata.username == user.username && metadata.credentials_saved
                });
        if !credentials_were_explicitly_saved {
            return Ok(None);
        }
        self.credential_recovery_attempted = true;
        self.private_credential_attempted = true;
        let stored = match self.load_credential_for_current_authority(&user.username) {
            Ok(stored) => stored,
            Err(crate::credential_store::CredentialStoreError::Backend) => {
                // No authentication request has been built or dispatched.
                // A transient permissions/lock/filesystem failure must not
                // permanently disable recovery for this process.
                self.resume_attempt = ResumeAttemptState::RetryableLocalFailure;
                self.credential_recovery_attempted = false;
                self.private_credential_attempted = false;
                self.credential_storage_warning =
                    Some("THUdo 私有凭证库暂时不可用，跨进程自动续接需要重新登录".to_owned());
                return Ok(None);
            }
            Err(_) => {
                // Invalid, foreign-device, or otherwise structurally unusable
                // records are not transient.  Keep this recovery boundary
                // consumed and require an explicit login/opt-in repair.
                self.credential_storage_warning =
                    Some("THUdo 私有凭证记录不可用，请重新登录确认自动续接".to_owned());
                return Ok(None);
            }
        };
        let Some(stored) = stored else {
            return Ok(None);
        };

        let metadata_stage = self
            .resume_account_metadata
            .as_ref()
            .filter(|metadata| metadata.username == user.username)
            .and_then(|metadata| metadata.academic_stage);
        if let (Some(stored_stage), Some(metadata_stage)) = (stored.stage, metadata_stage) {
            if stored_stage != metadata_stage {
                // A credential record and the account recovery shell are two
                // independently persisted routing contexts.  Do not guess if a
                // partial write, manual change, or copied file made them disagree.
                self.credential_storage_warning =
                    Some("本地凭证与学段恢复信息不一致，请重新登录确认学段".to_owned());
                return Ok(None);
            }
        }
        let graduate = stored
            .stage
            .or(metadata_stage)
            .map(|stage| stage == AcademicStage::Graduate);
        let stage_selection_explicit = stored.stage_selection_explicit
            || self
                .resume_account_metadata
                .as_ref()
                .filter(|metadata| metadata.username == user.username)
                .is_some_and(|metadata| metadata.stage_selection_explicit);
        // `login` owns the reset and primary-auth boundary. Do not manually
        // install the password into any session or cache before it proves the
        // account; the value is passed only to the Rust login method.
        // Boxing this nested primary-login future is intentional: the restore
        // path may enter the same authenticated downstream setup as an
        // explicit login, and the indirection keeps the two async state
        // machines from producing a recursive future type.
        let login_result = Box::pin(self.login_with_credentials(
            user.username.clone(),
            stored.password,
            graduate,
            false,
            true,
            true,
            stage_selection_explicit,
        ))
        .await;
        // `login_with_credentials` resets per-login state as part of its
        // normal explicit-login boundary. Keep the one-shot recovery gate
        // consumed unless that call really re-proved Identity. The
        // identity-only finish path releases the gate after a successful
        // proof; putting it back here would make the next independent expiry
        // incorrectly require a fresh interactive login.
        let status = match login_result {
            Ok(status) => status,
            Err(error) => {
                self.credential_recovery_attempted = true;
                return Err(error);
            }
        };
        if status.state != "authenticated" || !self.service_session_is_proven(ServiceId::Identity) {
            self.credential_recovery_attempted = true;
        }
        if bootstrap_portal
            && status.state == "authenticated"
            && self.service_session_is_proven(ServiceId::Identity)
        {
            if let Err(error) = self.ensure_portal_bootstrap(user).await {
                self.last_error = Some(error);
            }
        }
        Ok(Some(self.status()))
    }

    /// Starts primary identity authentication.  Plaintext credentials are
    /// converted to the page-provided SM2 wire value inside Rust and dropped
    /// after the request completes.
    pub async fn login(
        &mut self,
        username: String,
        password: String,
        graduate: Option<bool>,
        stage_selection_explicit: bool,
        trust_device: bool,
        remember_credentials: bool,
    ) -> Result<CampusRuntimeStatusDto, String> {
        self.login_with_credentials(
            username,
            password,
            graduate,
            trust_device,
            remember_credentials,
            false,
            graduate.is_some() && stage_selection_explicit,
        )
        .await
    }

    async fn login_with_credentials(
        &mut self,
        username: String,
        password: String,
        graduate: Option<bool>,
        trust_device: bool,
        remember_credentials: bool,
        recovery_only: bool,
        stage_selection_explicit: bool,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("identity", "login", async {
            let username = username.trim().to_owned();
            if username.trim().is_empty() {
                return self.fail("请输入用户名");
            }
            if password.is_empty() {
                return self.fail("请输入密码");
            }
            self.prepare_explicit_login(&username, &password)?;
            if self.persist_sessions {
                if recovery_only {
                    self.check_recovery_authority()?;
                } else {
                    self.identity
                        .transport()
                        .disable_cookie_snapshot_persistence();
                    self.recovery_lease = Some(
                        crate::session_persistence::begin_explicit_authority_with_opt_in(
                            &self.persistence_root,
                            &username,
                            remember_credentials,
                        )
                        .map_err(|_| {
                            self.record_error("登录恢复权限暂时无法更新，请检查应用数据目录权限")
                        })?,
                    );
                }
            }
            // Opting out is an explicit revocation for this account. A
            // missing or unsupported store is harmless; a real backend
            // failure remains visible so the user is not told that revocation
            // was confirmed when it was not.
            let credential_clear_warning = if !remember_credentials {
                match self.clear_credential_for_current_authority(&username) {
                    Ok(()) => None,
                    Err(_) => Some("THUdo 私有凭证库暂时不可用，无法确认已取消自动续接".to_owned()),
                }
            } else {
                None
            };
            let previous_identity = self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
                .map(|user| user.username)
                .or_else(|| {
                    self.resume_account_metadata
                        .as_ref()
                        .map(|value| value.username.clone())
                });
            let network_account = (previous_identity.as_deref() == Some(username.as_str()))
                .then(|| self.self_service_account_username.clone())
                .flatten();
            self.reset_for_login(recovery_only);
            if recovery_only && !self.sdk_identity_snapshot_once {
                // Preserve the independent service jars, while rebuilding the
                // expired authentication context like THU Info's fresh login.
                // This runs before discovery/submission, never after a POST
                // whose result is unknown.
                let config = &self.webvpn_identity_config;
                if self
                    .identity
                    .transport()
                    .cookie_jar()
                    .clear_primary_authentication_context(
                        config.identity_origin(),
                        config.oauth_origin(),
                        config.webvpn_origin(),
                    )
                    .is_err()
                {
                    self.schedule_safe_login_probe_retry();
                    return Err(reference_recovery::RETRY_NOTICE.to_owned());
                }
            }
            if !recovery_only
                && self.persist_sessions
                && !self.sdk_identity_snapshot_once
                && !crate::live_validation::enabled()
            {
                self.login_services =
                    login_services::LoginServicesState::start(username.clone(), network_account);
            }
            self.restored_session = false;
            self.resume_attempt = ResumeAttemptState::Consumed;
            self.stage_selection_explicit = graduate.is_some() && stage_selection_explicit;
            if let Some(graduate) = graduate {
                self.stage = if graduate {
                    AcademicStage::Graduate
                } else {
                    AcademicStage::Undergraduate
                };
                // A manual choice is authoritative for routing, but it is
                // not service proof. Registrar must still decode the exact
                // selected-stage calendar response before reporting it as
                // resolved.
                // A stage supplied by a fresh LoginPage selection still needs
                // Registrar proof.  A non-explicit stage carried by an older
                // or automatically inferred private record is already a
                // durable routing context, but it is not live service proof.
                self.stage_detected = !self.stage_selection_explicit;
            }
            self.primary_password = Some(password.clone());
            self.trust_device_requested = trust_device;
            self.remember_credentials = remember_credentials;
            self.credential_username = Some(username.clone());
            self.credential_recovery_attempted = false;
            self.recovery_only_pending_second_factor = false;
            if recovery_only {
                // The caller loaded this password from the matching system
                // credential record.  Do not require the plaintext value to
                // survive a 2FA pause merely to preserve that prior opt-in.
                self.credentials_persisted = true;
            }
            self.credential_storage_warning = credential_clear_warning;
            self.trusted_device_status = None;
            self.last_error = None;

            // The WebVPN entry point is the source of truth for the current
            // identity application id.  It also seeds the same Cookie jar that
            // the identity form and all later service handoffs use.  The old
            // hard-coded id is retained only as the initial profile value; it is
            // replaced here before any credential is submitted.
            // Capture after reset_for_login created the current transport.
            // A witness from the old Cookie jar cannot authorize a retry.
            let bootstrap_witness = self.identity.transport().replay_fence();
            let bootstrap = match WebVpnIdentityBootstrapper::new(
                self.webvpn_identity_config.clone(),
                self.identity.transport().clone(),
            )
            .discover()
            .await
            {
                Ok(bootstrap) => bootstrap,
                Err(error) => {
                    use crate::webvpn_identity::WebVpnIdentityError as E;
                    let transient = match &error {
                        E::Transport(_) => true,
                        E::HttpStatus { status } => {
                            status.is_server_error() || matches!(status.as_u16(), 408 | 429)
                        }
                        _ => false,
                    };
                    let retryable = recovery_only
                        && transient
                        && bootstrap_witness.permits_probe_retry(self.identity.transport());
                    // The bootstrap failure category is source-owned and
                    // account-independent, so it is safe to append to the
                    // recorded message: without it every bootstrap failure
                    // reaches the acceptance report as the coarse `other`.
                    let message =
                        self.record_primary_auth_error(format!("{error}（{}）", error.reason()));
                    if retryable {
                        self.schedule_safe_login_probe_retry();
                        return Err(reference_recovery::RETRY_NOTICE.to_owned());
                    }
                    return Err(message);
                }
            };
            self.identity
                .set_app_id(bootstrap.app_id().to_owned())
                .map_err(|error| self.record_primary_auth_error(error))?;
            self.identity
                .set_login_page_url(bootstrap.login_page_url())
                .map_err(|error| self.record_primary_auth_error(error))?;
            self.identity
                .set_login_form_encoding(bootstrap.form_encoding().clone())
                .map_err(|error| self.record_primary_auth_error(error))?;
            self.identity
                .set_login_submit_url(bootstrap.submit_url())
                .map_err(|error| self.record_primary_auth_error(error))?;

            let user = UserIdentity {
                username: username.clone(),
                display_name: None,
            };
            let input = LoginFormInput::new(&username, PasswordInput::plaintext(&password))
                .with_hidden_fields(bootstrap.hidden_fields())
                .with_device_name(DEFAULT_DEVICE_NAME)
                .with_fingerprint(&self.fingerprint)
                .with_generated_fingerprint("")
                .with_generated_fingerprint_v3("")
                .with_captcha("")
                // `singleLogin` is the identity service's cross-system SSO
                // switch. It must be sent for an ordinary login as well as for a
                // trusted-device login; `trust_device` controls the later
                // saveFinger request and has different semantics.
                .with_single_login("on");
            let outcome = if trust_device {
                let device_name = if self.persist_sessions {
                    DEFAULT_DEVICE_NAME
                } else {
                    "ThuKit terminal"
                };
                let options = TrustedDeviceOptions::new(&self.fingerprint, device_name);
                self.identity
                    .establish_with_trusted_device_and_public_key(
                        &mut self.coordinator,
                        input,
                        user,
                        Some(options),
                        bootstrap.sm2_public_key(),
                    )
                    .await
            } else {
                self.identity
                    .establish_with_trusted_device_and_public_key(
                        &mut self.coordinator,
                        input,
                        user,
                        None,
                        bootstrap.sm2_public_key(),
                    )
                    .await
            };
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(error) => {
                    let confirm_cookies = recovery_only
                        && matches!(
                            &error,
                            IdentitySessionError::Execution(_)
                                | IdentitySessionError::MissingAnchorTicket
                                | IdentitySessionError::InvalidAnchorTicket
                                | IdentitySessionError::LoginPageReturned
                                | IdentitySessionError::HttpStatus { .. }
                        );
                    let message = self.record_identity_session_error(error);
                    if confirm_cookies && !self.recovery.login_required {
                        self.schedule_identity_cookie_confirmation();
                    }
                    return Err(message);
                }
            };
            match outcome {
                IdentitySessionOutcome::RequiresSecondFactor(_) => {
                    if recovery_only {
                        // Automatic recovery cannot send or replay a code. The
                        // challenge is surfaced to the normal login flow, and
                        // the loaded password is dropped immediately.
                        self.recovery_only_pending_second_factor = true;
                        self.primary_password = None;
                        self.last_error =
                            Some("统一认证自动续接需要交互认证，请在登录页完成验证".to_owned());
                    }
                    Ok(self.status())
                }
                IdentitySessionOutcome::Authenticated(result) => {
                    let finish = if recovery_only {
                        self.finish_authenticated_identity_only(result).await
                    } else {
                        self.finish_authenticated(result).await
                    };
                    if let Err(error) = finish {
                        // Identity authentication is already proven at this point.
                        // Keep that session available when an optional downstream
                        // handoff is unavailable so the UI can show an authenticated
                        // shell and retry the affected data service later.
                        self.last_error = Some(error);
                    }
                    Ok(self.status())
                }
            }
        })
        .await
    }

    pub async fn send_second_factor_code(
        &mut self,
        method: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("identity", "send_second_factor_code", async {
            self.allow_second_factor_operation()?;
            if self.service_second_factor.is_some()
                && self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Identity)
                    .state
                    != ServiceSessionState::RequiresSecondFactor
            {
                return self.send_service_second_factor_code(method).await;
            }
            let method = SecondAuthMethod::from_wire(method.trim());
            self.identity
                .send_second_factor_code(&self.coordinator, method)
                .await
                .map_err(|error| self.record_error(error))?;
            self.last_error = None;
            Ok(self.status())
        })
        .await
    }

    pub fn service_second_factor_methods(&self) -> Vec<String> {
        self.current_service_second_factor()
            .map(|challenge| {
                challenge
                    .challenge
                    .methods
                    .iter()
                    .map(|method| second_factor_method_name(method).to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn current_service_second_factor(&self) -> Option<&PendingServiceSecondFactor> {
        if !self.service_session_is_proven(ServiceId::Identity) {
            return None;
        }
        self.service_second_factor.as_ref().filter(|pending| {
            !pending.challenge.methods.is_empty()
                && pending
                    .challenge
                    .expires_at
                    .is_none_or(|expiry| expiry > Utc::now())
        })
    }

    fn allow_second_factor_operation(&self) -> Result<(), String> {
        // A debug validation batch pauses automatic data reads, not the
        // user's explicit continuation of the challenge that paused it.
        // Never clear the batch guard or start another batch from here.
        if self.current_service_second_factor().is_some() {
            Ok(())
        } else {
            self.allow_live_operation()
        }
    }

    fn allow_new_identity_handoff(&self) -> Result<(), String> {
        if self.service_second_factor.is_some()
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .state
                == ServiceSessionState::RequiresSecondFactor
        {
            return Err("请先完成当前服务的二次认证；失效后请显式重新登录".to_owned());
        }
        Ok(())
    }

    async fn pause_for_service_second_factor(
        &mut self,
        target: ServiceSecondFactorTarget,
    ) -> Result<(), String> {
        self.allow_new_identity_handoff()?;
        if !self.service_session_is_proven(ServiceId::Identity) {
            return self.fail("请先完成统一认证");
        }
        let service = match target {
            ServiceSecondFactorTarget::Portal => "webvpn",
            ServiceSecondFactorTarget::CampusCard => "campus_card",
            ServiceSecondFactorTarget::Electricity => "electricity",
            ServiceSecondFactorTarget::Reserves => "reserves",
            ServiceSecondFactorTarget::LibraryBooking => "library",
            ServiceSecondFactorTarget::LibraryRoom => "library_room",
        };
        trace_session_reuse(service, "mfa_required");
        let message = match target {
            ServiceSecondFactorTarget::Portal => "WebVPN 门户需要二次认证，请在登录页完成验证",
            ServiceSecondFactorTarget::CampusCard => "校园卡需要二次认证，请在登录页完成验证",
            ServiceSecondFactorTarget::Electricity => "电费需要二次认证，请在登录页完成验证",
            ServiceSecondFactorTarget::Reserves => "教参服务需要二次认证，请在登录页完成验证",
            ServiceSecondFactorTarget::LibraryBooking => {
                "图书馆预约记录需要二次认证，请在登录页完成验证"
            }
            ServiceSecondFactorTarget::LibraryRoom => "研读间服务需要二次认证，请在登录页完成验证",
        };
        let challenge = self
            .identity
            .discover_service_second_factor()
            .await
            .map_err(|_| self.record_error(message))?;
        self.service_second_factor = Some(PendingServiceSecondFactor { target, challenge });
        if target == ServiceSecondFactorTarget::Electricity {
            return Err(self.record_business_failure(
                "electricity",
                "electricity_handoff",
                "electricity_second_factor_required",
            ));
        }
        Err(self.record_error(message))
    }

    pub async fn send_service_second_factor_code(
        &mut self,
        method: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("identity", "send_service_second_factor_code", async {
            self.allow_second_factor_operation()?;
            let challenge = self
                .current_service_second_factor()
                .cloned()
                .ok_or_else(|| self.record_error("目标服务二次认证未确认"))?;
            self.identity
                .send_service_second_factor_code(
                    &challenge.challenge,
                    crate::identity::SecondAuthMethod::from_wire(method.trim()),
                )
                .await
                .map_err(|_| self.record_error("目标服务验证码发送失败，请稍后重试"))?;
            self.last_error = None;
            Ok(self.status())
        })
        .await
    }

    pub async fn complete_service_second_factor(
        &mut self,
        verification_code: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("identity", "complete_service_second_factor", async {
            // Preserve the backend-only WeChat runner's existing ABI. The normal
            // public bridge below passes the user's selected method explicitly.
            self.complete_service_second_factor_with_method(
                SecondAuthMethod::Wechat,
                verification_code,
            )
            .await
        })
        .await
    }

    async fn complete_service_second_factor_with_method(
        &mut self,
        method: SecondAuthMethod,
        verification_code: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        self.allow_second_factor_operation()?;
        if verification_code.trim().is_empty() {
            return self.fail("请输入验证码");
        }
        let pending = self
            .current_service_second_factor()
            .cloned()
            .ok_or_else(|| self.record_error("目标服务二次认证未确认"))?;
        let method = self
            .identity
            .service_second_factor_wire_method(&pending.challenge, method)
            .map_err(|_| self.record_error("目标服务二次认证方式不可用"))?;
        // Claim the challenge before I/O. Only an explicit code rejection
        // leaves it available for another user-entered code. A timeout, 503,
        // malformed success or failed redirect has an unknown consumption
        // outcome and must never expose the same verification for replay.
        self.service_second_factor = None;
        let trust = self.trust_device_requested.then(|| {
            TrustedDeviceOptions::new(
                &self.fingerprint,
                if self.persist_sessions {
                    DEFAULT_DEVICE_NAME
                } else {
                    "ThuKit terminal"
                },
            )
        });
        let completion = self
            .identity
            .complete_service_second_factor_with_trusted_device(
                &pending.challenge,
                method,
                verification_code.trim(),
                trust,
            )
            .await;
        self.trusted_device_status = self
            .identity
            .trusted_device_registration_status()
            .map(|status| trusted_device_status_name(status).to_owned());
        let completed = match completion {
            Ok(completed) => completed,
            Err(error) => {
                if matches!(
                    &error,
                    crate::identity_session::IdentitySessionError::VerificationCodeRejected
                ) {
                    self.service_second_factor = Some(pending);
                }
                let reason = match error {
                    crate::identity_session::IdentitySessionError::VerificationCodeRejected => {
                        String::from("service_verification_code_rejected")
                    }
                    crate::identity_session::IdentitySessionError::SecondFactorNotVerified => {
                        String::from("service_verification_unconfirmed")
                    }
                    crate::identity_session::IdentitySessionError::MissingSecondFactorRedirect => {
                        String::from("service_verification_redirect_missing")
                    }
                    crate::identity_session::IdentitySessionError::SecondFactorUnexpectedRoute => {
                        String::from("service_verification_redirect_untrusted")
                    }
                    _ => String::from("service_verification_unconfirmed"),
                };
                return Err(self.record_error(format!("目标服务二次认证失败：{reason}")));
            }
        };
        let target = service_second_factor_retry_target(pending.target);
        self.service_second_factor = None;
        let user = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .ok_or_else(|| self.record_error("统一认证会话缺少用户信息"))?;
        match target {
            ServiceSecondFactorTarget::Portal => {
                self.portal_failure = None;
                let identity_client = self.identity.identity().client().clone();
                let card_origin = Url::parse(CAMPUS_CARD_BASE_URL)
                    .map_err(|_| self.record_card_session_error("校园卡服务地址无效"))?;
                let target = completed_service_second_factor_handoff(
                    ServiceSecondFactorTarget::Portal,
                    &identity_client,
                    &completed.response,
                    &card_origin,
                )
                .ok_or_else(|| self.record_error("WebVPN 门户未返回目标服务跳转"))?;
                self.finish_portal_target(&user, target).await?;
            }
            ServiceSecondFactorTarget::Electricity => {
                let flow = self.configured_electricity_flow()?;
                let client = self.identity.identity().client().clone();
                let handoff =
                    electricity_auth::selected_target_checked(&client, &completed.response, &flow)
                        .map_err(|reason| {
                            self.record_business_failure(
                                "electricity",
                                "electricity_handoff",
                                reason,
                            )
                        })?;
                self.finish_electricity_with_flow(&user, handoff, &flow)
                    .await?;
            }
            ServiceSecondFactorTarget::CampusCard => {
                let identity_client = self.identity.identity().client().clone();
                let card_origin = self.configured_card_origin()?;
                let handoff = completed_service_second_factor_handoff(
                    ServiceSecondFactorTarget::CampusCard,
                    &identity_client,
                    &completed.response,
                    &card_origin,
                )
                .ok_or_else(|| self.record_card_session_error("校园卡统一认证未返回服务跳转"))?;
                self.finish_card_handoff(&user, handoff).await?;
            }
            ServiceSecondFactorTarget::Reserves
            | ServiceSecondFactorTarget::LibraryBooking
            | ServiceSecondFactorTarget::LibraryRoom => {
                let config = self.webvpn_identity_config.clone();
                let mapping = identity_app_auth::mapping_base(target)
                    .ok_or_else(|| self.record_error("目标服务身份配置无效"))?;
                let identity_client = self.identity.identity().client().clone();
                let handoff = identity_app_auth::selected_handoff(
                    &identity_client,
                    &completed.response,
                    mapping,
                    &config,
                )
                .ok_or_else(|| self.record_error("目标服务统一认证未返回服务跳转"))?;
                self.finish_completed_identity_app_handoff(&user, target, handoff)
                    .await?;
            }
        }
        self.persist_resume_state(&user)?;
        self.release_completed_interaction();
        self.last_error = None;
        self.advance_login_services().await;
        Ok(self.status())
    }

    pub async fn complete_second_factor(
        &mut self,
        method: String,
        verification_code: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("identity", "complete_second_factor", async {
            self.allow_second_factor_operation()?;
            if verification_code.trim().is_empty() {
                return self.fail("请输入验证码");
            }
            let method = SecondAuthMethod::from_wire(method.trim());
            if self.service_second_factor.is_some()
                && self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Identity)
                    .state
                    != ServiceSessionState::RequiresSecondFactor
            {
                return self
                    .complete_service_second_factor_with_method(method, verification_code)
                    .await;
            }
            let primary_password = self.primary_password.take();
            let completion = self
                .identity
                .complete_second_factor(&mut self.coordinator, method, &verification_code)
                .await;
            if completion.is_ok() || self.status().state == "requires_second_factor" {
                self.primary_password = primary_password;
            }
            let result = completion.map_err(|error| self.record_error(error))?;
            let recovery_only = self.recovery_only_pending_second_factor;
            self.recovery_only_pending_second_factor = false;
            let finish = if recovery_only {
                self.finish_authenticated_identity_only(result).await
            } else {
                self.finish_authenticated(result).await
            };
            if let Err(error) = finish {
                // The second factor completed the identity session.  A later Learn
                // or Registrar failure must not turn that verified login into a
                // signed-out state.
                self.last_error = Some(error);
            }
            self.release_completed_interaction();
            Ok(self.status())
        })
        .await
    }

    /// Local-only hydration: never restores Identity or establishes a service.
    /// A miss is not an empty overview and must be followed by the normal reader.
    pub fn peek_overview(
        &mut self,
        date: String,
    ) -> Result<Option<CampusOverviewFacadeDto>, String> {
        self.allow_live_operation()?;
        let date = NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| String::from("日期格式无效"))?;
        let Some(user) = self.cache_user_for_read()? else {
            return Ok(None);
        };
        self.apply_reference_academic_stage(&user);
        let cache = JsonFileCache::<CampusOverviewCachePayload>::new(
            overview_cache_path_for_account_stage(&self.cache_path, &user.username, self.stage),
            CAMPUS_OVERVIEW_CACHE_SCHEMA_VERSION,
            CAMPUS_OVERVIEW_CACHE_SERVICE,
        );
        let semester = if self.semester != AUTO_SEMESTER {
            self.semester.as_str()
        } else {
            self.semester_config.trim()
        };
        let cached = read_account_bound_overview_cache(
            &cache,
            &user.username,
            self.stage,
            date,
            semester,
            SystemTime::now(),
        );
        Ok(matches!(cached.status.as_str(), "ready" | "stale").then_some(cached))
    }

    pub fn load_experience_preferences(
        &self,
    ) -> Result<super::experience::ExperiencePreferencesDto, String> {
        let user = self.cache_user_for_read()?.ok_or("请先登录后设置首页")?;
        let cache = self.experience_preferences_cache(&user.username);
        match cache
            .read()
            .map_err(|_| "首页设置读取失败，请重试".to_owned())?
        {
            None => Ok(super::experience::ExperiencePreferencesDto::default()),
            Some(envelope) => {
                if envelope.payload.account_scope != cache_account_scope(&user.username) {
                    return Err("首页设置账号不一致，已拒绝读取".to_owned());
                }
                envelope.payload.preferences.validate()?;
                Ok(envelope.payload.preferences)
            }
        }
    }

    pub fn save_experience_preferences(
        &self,
        preferences: super::experience::ExperiencePreferencesDto,
    ) -> Result<super::experience::ExperiencePreferencesDto, String> {
        let user = self.cache_user_for_read()?.ok_or("请先登录后设置首页")?;
        preferences.validate()?;
        self.experience_preferences_cache(&user.username)
            .write(super::experience::ExperiencePreferencesPayload {
                account_scope: cache_account_scope(&user.username),
                preferences: preferences.clone(),
            })
            .map_err(|_| "首页设置保存失败，请重试".to_owned())?;
        Ok(preferences)
    }

    fn experience_preferences_cache(
        &self,
        username: &str,
    ) -> JsonFileCache<super::experience::ExperiencePreferencesPayload> {
        let context = serde_json::to_string(&("experience-v1", username.trim()))
            .expect("presentation scope contains only strings");
        JsonFileCache::new(
            account_cache_path(&self.cache_path, &context),
            1,
            "experience-v1",
        )
    }

    /// Public SDK result form for the service hall's pending workflow tasks.
    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub async fn read_thos_pending(
        &mut self,
        force_refresh: bool,
    ) -> Result<crate::read::ReadResult<crate::service_hall::PendingTasks>, crate::error::Error>
    {
        use crate::auth::AccountAuthState;
        use crate::error::{Error, ErrorCode, Service};

        let identity = self.auth_status().identity().state();
        let code = match identity {
            AccountAuthState::Authenticated => None,
            AccountAuthState::SignedOut => Some(ErrorCode::SessionRequired),
            AccountAuthState::Expired | AccountAuthState::RestoredUnverified => {
                Some(ErrorCode::SessionExpired)
            }
            AccountAuthState::NeedsInteraction => Some(ErrorCode::InteractionRequired),
            AccountAuthState::Authenticating => Some(ErrorCode::InteractionInProgress),
        };
        if let Some(code) = code {
            return Err(Error::new(Service::ServiceHall, code));
        }

        crate::telemetry::observe(
            "info",
            "load_thos_pending",
            thos_runtime::read(self, force_refresh),
        )
        .await
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    fn ensure_cached_thos_identity(&self) -> Result<(), crate::error::Error> {
        use crate::auth::AccountAuthState;
        use crate::error::{Error, ErrorCode, Service};

        let code = match self.auth_status().identity().state() {
            AccountAuthState::Authenticated => None,
            AccountAuthState::SignedOut => Some(ErrorCode::SessionRequired),
            AccountAuthState::Expired | AccountAuthState::RestoredUnverified => {
                Some(ErrorCode::SessionExpired)
            }
            AccountAuthState::NeedsInteraction => Some(ErrorCode::InteractionRequired),
            AccountAuthState::Authenticating => Some(ErrorCode::InteractionInProgress),
        };
        match code {
            Some(code) => Err(Error::new(Service::ServiceHall, code)),
            None => Ok(()),
        }
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn cached_thos_pending(
        &self,
    ) -> Result<crate::read::ReadResult<crate::service_hall::PendingTasks>, crate::error::Error>
    {
        use crate::error::{Error, ErrorCode, Service};

        self.ensure_cached_thos_identity()?;
        thos_runtime::cached(self)
            .ok_or_else(|| Error::new(Service::ServiceHall, ErrorCode::CacheMiss))
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn cached_thos_services(
        &self,
    ) -> Result<super::thos::ThosServicesDto, crate::error::Error> {
        use crate::error::{Error, ErrorCode, Service};

        self.ensure_cached_thos_identity()?;
        thos_runtime::cached_services(self)
            .ok_or_else(|| Error::new(Service::ServiceHall, ErrorCode::CacheMiss))
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn cached_thos_task_list(
        &self,
        kind: &str,
    ) -> Result<super::thos::ThosTaskListDto, crate::error::Error> {
        use crate::error::{Error, ErrorCode, Service};

        self.ensure_cached_thos_identity()?;
        thos_runtime::cached_task_list(self, kind)
            .ok_or_else(|| Error::new(Service::ServiceHall, ErrorCode::CacheMiss))
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn cached_thos_phase_steps(
        &self,
        task_id: &str,
    ) -> Result<super::thos::ThosPhaseStepsDto, crate::error::Error> {
        use crate::error::{Error, ErrorCode, Service};

        self.ensure_cached_thos_identity()?;
        thos_runtime::cached_phase_steps(self, task_id)
            .ok_or_else(|| Error::new(Service::ServiceHall, ErrorCode::CacheMiss))
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn thos_task_list_cache_is_fresh(&self, kind: &str) -> bool {
        thos_runtime::task_list_cache_is_fresh(self, kind)
    }

    /// The service hall's pending workflow tasks, independent of academic data.
    pub async fn load_thos_pending(
        &mut self,
        force_refresh: bool,
    ) -> Result<super::thos::ThosPendingDto, String> {
        let result = crate::telemetry::observe(
            "info",
            "load_thos_pending",
            thos_runtime::read(self, force_refresh),
        )
        .await
        .map_err(thos_compat_error)?;
        Ok(super::thos::pending_dto(result))
    }

    /// Complete, read-only online service hall catalogue.
    pub async fn load_thos_services(
        &mut self,
        force_refresh: bool,
    ) -> Result<super::thos::ThosServicesDto, String> {
        crate::telemetry::observe(
            "info",
            "load_thos_services",
            thos_runtime::read_services(self, force_refresh),
        )
        .await
    }

    /// Completed items, drafts, unread copies and phased workflows from THOS.
    /// The selector is closed over these four read-only views in Rust.
    pub async fn load_thos_task_list(
        &mut self,
        kind: String,
        force_refresh: bool,
    ) -> Result<super::thos::ThosTaskListDto, String> {
        crate::telemetry::observe(
            "info",
            "load_thos_task_list",
            thos_runtime::read_task_list(self, kind, force_refresh),
        )
        .await
    }

    /// Read one stage's steps using only a task selector from the complete,
    /// recent THOS phases list in this account-bound Runtime.
    pub async fn load_thos_phase_steps(
        &mut self,
        task_id: String,
        force_refresh: bool,
    ) -> Result<super::thos::ThosPhaseStepsDto, String> {
        crate::telemetry::observe(
            "info",
            "load_thos_phase_steps",
            thos_runtime::read_phase_steps(self, task_id, force_refresh),
        )
        .await
    }

    /// Looks up one course result by the caller's course number.
    ///
    /// The student id the service's query needs is derived inside this Runtime
    /// from the proven identity, so it never appears as an argument, a return
    /// value, or a log field.
    pub async fn load_course_score_result(
        &mut self,
        course_id: &str,
    ) -> Result<super::thos::ThosCourseScoreDto, String> {
        crate::telemetry::observe(
            "course_score",
            "load_course_score_result",
            thos_runtime::read_course_score(self, course_id),
        )
        .await
    }

    pub async fn load_overview(&mut self, date: String) -> Result<CampusOverviewFacadeDto, String> {
        self.load_overview_with_refresh(date, false).await
    }

    /// Explicit user refresh bypasses a fresh cache, but never bypasses the
    /// transport gate, account binding, service proofs or bounded recovery.
    pub async fn refresh_overview(
        &mut self,
        date: String,
    ) -> Result<CampusOverviewFacadeDto, String> {
        self.load_overview_with_refresh(date, true).await
    }

    async fn load_overview_with_refresh(
        &mut self,
        date: String,
        force_refresh: bool,
    ) -> Result<CampusOverviewFacadeDto, String> {
        let result = self
            .load_overview_with_refresh_raw(date, force_refresh)
            .await?;
        schedule_editor::overlay_overview(self, result)
    }

    async fn load_overview_with_refresh_raw(
        &mut self,
        date: String,
        force_refresh: bool,
    ) -> Result<CampusOverviewFacadeDto, String> {
        crate::telemetry::observe("overview", "load_overview", async {
            self.allow_live_operation()?;
            let date = NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                .map_err(|_| String::from("日期格式无效"))?;
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None => self.ensure_identity_user_for_live_read().await?,
            };
            self.apply_reference_academic_stage(&user);

            // Hydrated overview data follows the same rule as the Reference
            // client's persisted Redux state: a validated value for the
            // requested day is usable before any downstream handoff.  The
            // path is account+stage scoped and does not require the live
            // semester to be rediscovered after a process restart.
            let overview_cache = JsonFileCache::<CampusOverviewCachePayload>::new(
                overview_cache_path_for_account_stage(&self.cache_path, &user.username, self.stage),
                CAMPUS_OVERVIEW_CACHE_SCHEMA_VERSION,
                CAMPUS_OVERVIEW_CACHE_SERVICE,
            );
            let configured_overview_semester = if self.semester != AUTO_SEMESTER {
                self.semester.clone()
            } else {
                self.semester_config.trim().to_owned()
            };
            let cached = read_account_bound_overview_cache(
                &overview_cache,
                &user.username,
                self.stage,
                date,
                &configured_overview_semester,
                SystemTime::now(),
            );
            let stale_cache = (cached.status == "stale"
                || (force_refresh && cached.status == "ready"))
                .then(|| {
                    let mut fallback = cached.clone();
                    fallback.status = "stale".to_owned();
                    fallback
                });
            if cached.status == "ready" && !force_refresh {
                self.last_error = None;
                return Ok(cached);
            }

            let mut learn = self.service_session_is_proven(ServiceId::Learn);
            let mut registrar = self.service_session_is_proven(ServiceId::Registrar);

            // A stale hydrated value is immediately useful when the primary
            // Identity proof is absent.  Once Identity is already proven,
            // however, a stale overview should get the same one-shot lazy
            // Learn/Registrar refresh opportunity as a cache miss; a failed
            // handoff or read still falls back to this explicitly stale DTO.
            if stale_cache.is_some()
                && !learn
                && !registrar
                && !self.service_session_is_proven(ServiceId::Identity)
            {
                let _ = self.try_restore_identity_for_cache_refresh().await;
                if !self.service_session_is_proven(ServiceId::Identity) {
                    self.last_error = None;
                    return Ok(stale_cache.expect("stale cache checked above"));
                }
            }

            // A cache miss, or a stale cache for which an already-proven live
            // academic service is available, is the first point at which the
            // current Identity proof is required.  The account context above
            // may be recovered from an expired snapshot/metadata, but it is
            // never sufficient to authorize a live handoff.
            if !self.service_session_is_proven(ServiceId::Identity) {
                user = self.ensure_identity_user_for_live_read().await?;
                self.apply_reference_academic_stage(&user);
            }

            // Cache miss (or a stale cache with an already proven service) is
            // the only point at which the Rust runtime may establish the
            // academic services.  Flutter never performs this handoff before
            // asking for the overview.  Learn is established first because
            // the current Registrar WebVPN proof is obtained from its shared
            // INFO/academic route; an existing independent Registrar proof
            // remains usable if Learn is unavailable.
            if !learn && !registrar {
                if self
                    .establish_service_session(String::from("learn"))
                    .await
                    .is_err()
                {
                    if let Some(stale) = stale_cache.as_ref().cloned() {
                        self.last_error = None;
                        return Ok(stale);
                    }
                }
                learn = self.service_session_is_proven(ServiceId::Learn);
                registrar = self.service_session_is_proven(ServiceId::Registrar);
            }
            if !registrar && self.service_session_is_proven(ServiceId::Learn) {
                // Keep the already proven Learn source available if the
                // independent Registrar handoff fails.  The live resolver
                // can still return a partial overview; a stale cache is only
                // selected after that live partial attempt fails.
                let _ = self
                    .establish_service_session(String::from("registrar"))
                    .await;
                registrar = self.service_session_is_proven(ServiceId::Registrar);
            }

            if !learn && !registrar {
                if let Some(stale) = stale_cache.as_ref().cloned() {
                    self.last_error = None;
                    return Ok(stale);
                }
                return Err(self
                    .last_error
                    .clone()
                    .unwrap_or_else(|| String::from("校园概览服务会话未建立，请重试")));
            }
            let (mut result, mut live_payload, recovery) =
                self.load_overview_live_once(date, learn, registrar).await?;

            // The live adapter retains typed SessionExpired evidence for the
            // Learn and Registrar sections.  Only that evidence opens the
            // existing one-shot academic refresh gates.  A transport,
            // parser, or business error leaves the result alone and therefore
            // cannot trigger a surprise login chain.
            if !recovery.is_empty() {
                if recovery.learn_session_expired {
                    self.invalidate_learn_session();
                    let _ = self
                        .refresh_academic_service_after_expiry(ServiceId::Learn)
                        .await;
                }
                if recovery.registrar_session_expired {
                    self.invalidate_registrar_session();
                    let _ = self
                        .refresh_academic_service_after_expiry(ServiceId::Registrar)
                        .await;
                }

                // Re-read only with proofs that actually survived the bounded
                // refresh.  This preserves a usable partial overview when one
                // academic service recovered but the other did not, and avoids
                // querying a service whose refresh gate already failed.
                learn = self.service_session_is_proven(ServiceId::Learn);
                registrar = self.service_session_is_proven(ServiceId::Registrar);
                if learn || registrar {
                    if let Ok((retried, retried_payload, _)) =
                        self.load_overview_live_once(date, learn, registrar).await
                    {
                        result = retried;
                        live_payload = retried_payload;
                    }
                }
            }
            let live_payload_present = live_payload.is_some();
            if let Some(overview) = live_payload {
                let payload = CampusOverviewCachePayload {
                    account_scope: cache_account_scope(&user.username),
                    stage: self.stage,
                    date,
                    generated_at: overview.generated_at,
                    overview,
                };
                if campus_overview_cache_payload_is_valid(
                    &payload,
                    &user.username,
                    self.stage,
                    date,
                    &configured_overview_semester,
                ) {
                    if let Err(error) = overview_cache.write(&payload) {
                        tracing::warn!(
                            target: "thukit::storage",
                            event = "overview_cache_write_failed",
                            reason = "storage_io",
                            error = %error
                        );
                    }
                }
            }
            if result.status == "error" {
                if let Some(stale) = stale_cache.as_ref().cloned() {
                    self.last_error = None;
                    return Ok(stale);
                }
                result.error = Some(String::from("校园数据服务暂时不可用，请稍后重试"));
            }
            if live_payload_present && result.status != "error" {
                self.last_error = None;
                self.persist_resume_state_after_live_read(&user, "overview");
            }
            Ok(result)
        })
        .await
    }

    async fn load_overview_live_once(
        &self,
        date: NaiveDate,
        learn: bool,
        registrar: bool,
    ) -> Result<
        (
            CampusOverviewFacadeDto,
            Option<CampusOverview>,
            CampusOverviewRecoveryHints,
        ),
        String,
    > {
        let (source, scoped_learn, scoped_registrar) = if learn && self.learn_source.is_some() {
            (
                self.learn_source
                    .as_ref()
                    .expect("learn source checked above"),
                true,
                registrar && self.grades_source.is_some(),
            )
        } else if registrar && self.grades_source.is_some() {
            (
                self.grades_source
                    .as_ref()
                    .expect("registrar source checked above"),
                false,
                true,
            )
        } else {
            return Err(String::from("校园概览服务会话未建立，请重试"));
        };
        let scoped: Arc<dyn crate::services::CampusDataSource> =
            Arc::new(source.scoped_to_services(scoped_learn, scoped_registrar));
        Ok(CampusOverviewFacade::live(scoped)
            .load_with_payload_and_recovery(date)
            .await)
    }

    /// Loads the complete current semester calendar in one logical read.
    ///
    /// `CampusLiveDataSource::list_schedule` delegates the inclusive local
    /// date range to `RegistrarClient::fetch_calendar_range`, which serializes
    /// the existing 28-day windows through the shared transport gate. The
    /// result is cached by account, semester, and academic stage so changing
    /// weeks in Flutter never issues another day-sized request.
    pub async fn load_semester_schedule(&mut self) -> Result<CampusSemesterScheduleDto, String> {
        self.load_semester_schedule_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_semester_schedule_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<CampusSemesterScheduleDto, String> {
        crate::telemetry::observe("registrar", "load_semester_schedule", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            self.apply_reference_academic_stage(&user);

            let configured_semester = self.semester_config.trim().to_owned();
            let cache_allowed = self.stage_context_available_for_cache();
            let mut stale_cache = None;
            if cache_allowed {
                // Resolve an exact semester from the Rust-owned index (or the
                // already validated Learn semester cache) before touching a
                // semester-specific calendar file. If no index exists, the
                // bounded scanner below can still recover a valid calendar
                // from an earlier installation without guessing from today.
                let resolved_semester = self.resolve_schedule_cache_semester(&user);
                let mut candidate = self
                    .semester_schedule_snapshot
                    .clone()
                    .filter(|snapshot| {
                        schedule_cache_matches_context(
                            &snapshot.payload,
                            &user.username,
                            &configured_semester,
                            self.stage,
                        )
                    })
                    .map(|snapshot| SemesterScheduleCacheCandidate {
                        payload: snapshot.payload,
                        path: None,
                    });

                if candidate.is_none() {
                    if let Some(semester) = resolved_semester.as_deref() {
                        let path = academic_schedule_cache_path(
                            &self.cache_path,
                            &user.username,
                            semester,
                            self.stage,
                        );
                        let cache = JsonFileCache::<SemesterScheduleCachePayload>::new(
                            &path,
                            SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION,
                            SEMESTER_SCHEDULE_CACHE_SERVICE,
                        );
                        match cache.read() {
                            Ok(Some(envelope))
                                if schedule_cache_matches_context(
                                    &envelope.payload,
                                    &user.username,
                                    &configured_semester,
                                    self.stage,
                                ) =>
                            {
                                candidate = Some(SemesterScheduleCacheCandidate {
                                    payload: envelope.payload,
                                    path: Some(path),
                                });
                            }
                            Ok(Some(_)) | Ok(None) => {}
                            Err(error) => {
                                tracing::warn!(
                                    target: "thukit::storage",
                                    event = "semester_schedule_cache_read_failed",
                                    reason = "cache_unavailable",
                                    error = %error
                                );
                            }
                        }
                    }
                }

                if candidate.is_none() {
                    candidate = find_semester_schedule_cache(
                        &self.cache_path,
                        &user.username,
                        self.stage,
                        if configured_semester == AUTO_SEMESTER {
                            None
                        } else {
                            Some(configured_semester.as_str())
                        },
                    );
                }

                if let Some(candidate) = candidate {
                    self.adopt_schedule_cache_context(&candidate.payload);
                    let expected_path = academic_schedule_cache_path(
                        &self.cache_path,
                        &user.username,
                        &candidate.payload.semester,
                        self.stage,
                    );
                    if candidate.path.as_deref() != Some(expected_path.as_path()) {
                        // A valid legacy cache is migrated only after all
                        // account/stage/semester/event checks above pass.
                        // Failure to migrate never turns a usable read into a
                        // false backend error.
                        let migration = JsonFileCache::<SemesterScheduleCachePayload>::new(
                            &expected_path,
                            SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION,
                            SEMESTER_SCHEDULE_CACHE_SERVICE,
                        );
                        if let Err(error) = migration.write(&candidate.payload) {
                            tracing::warn!(
                                target: "thukit::storage",
                                event = "semester_schedule_cache_migration_failed",
                                reason = "storage_io",
                                error = %error
                            );
                        }
                    }
                    let fresh = schedule_cache_is_fresh(&candidate.payload.generated_at);
                    let usable = fresh || schedule_cache_is_usable(&candidate.payload.generated_at);
                    if usable
                        && (policy == RuntimeReadPolicy::CacheOnly
                            || (fresh && policy != RuntimeReadPolicy::Refresh))
                    {
                        let snapshot = SemesterScheduleSnapshot {
                            payload: candidate.payload,
                            source: "cache",
                            status: if fresh { "ready" } else { "stale" },
                            error: None,
                        };
                        self.semester_schedule_snapshot = Some(snapshot.clone());
                        self.last_error = None;
                        return self.map_semester_schedule_snapshot(&snapshot);
                    }
                    if policy != RuntimeReadPolicy::Refresh && usable {
                        stale_cache = Some(Self::cache_snapshot(candidate.payload));
                    }
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }

            // A stale, fully validated calendar is useful when the current
            // Identity proof is absent.  If this installation has an explicit
            // private-credential opt-in (or a restored Cookie candidate), let
            // the Rust runtime spend its one bounded identity-resume attempt
            // before falling back to the same explicitly stale snapshot. A
            // cache read without that opt-in remains strictly offline.
            if !self.service_session_is_proven(ServiceId::Registrar) {
                if !self.service_session_is_proven(ServiceId::Identity) {
                    let _ = self.try_restore_identity_for_cache_refresh().await;
                    if !self.service_session_is_proven(ServiceId::Identity) {
                        if let Some(snapshot) = stale_cache.take() {
                            return self.return_stale_schedule(snapshot);
                        }
                    }
                }
                // There is no cache to serve, or Identity is already proven
                // and a stale cache deserves one live refresh opportunity. The
                // Rust read boundary owns this one lazy identity check;
                // Flutter must not preflight the service handoff.
                user = self.ensure_identity_user_for_live_read().await?;
                self.apply_reference_academic_stage(&user);
                if let Err(error) = self
                    .ensure_academic_reader_session(ServiceId::Registrar)
                    .await
                {
                    if let Some(snapshot) = stale_cache.take() {
                        return self.return_stale_schedule(snapshot);
                    }
                    return Err(error);
                }
                if !self.service_session_is_proven(ServiceId::Registrar) {
                    if let Some(snapshot) = stale_cache.take() {
                        return self.return_stale_schedule(snapshot);
                    }
                    return self.fail("教务服务会话建立状态未确认，请稍后重试");
                }
            }

            let first_day = self
                .semester_first_day
                .or_else(|| {
                    self.semester_schedule_snapshot
                        .as_ref()
                        .map(|s| s.payload.first_day)
                })
                .and_then(semester_teaching_first_day)
                .ok_or_else(|| String::from("当前学期开始日期未确认，无法读取完整课表"))?;
            let last_day = self
                .semester_last_day
                .or_else(|| {
                    self.semester_schedule_snapshot
                        .as_ref()
                        .map(|s| s.payload.last_day)
                })
                .ok_or_else(|| String::from("当前学期结束日期未确认，无法读取完整课表"))?;
            if first_day > last_day {
                return self.fail("当前学期日期范围无效，无法读取完整课表");
            }

            let source = self
                .grades_source
                .clone()
                .ok_or_else(|| String::from("教务课表读取能力未建立，请重新建立教务会话"))?;
            let range = campus_date_range_between(first_day, last_day)?;
            let events = match source.list_schedule(range.clone()).await {
                Ok(events) => events,
                Err(error) if error.is_session_expired(ServiceId::Registrar) => {
                    self.invalidate_registrar_session();
                    let retry = if self
                        .refresh_academic_service_after_expiry(ServiceId::Registrar)
                        .await
                        .is_ok()
                    {
                        if let Some(refreshed) = self.grades_source.clone() {
                            refreshed
                                .list_schedule(range)
                                .await
                                .map_err(|error| error.to_string())
                        } else {
                            Err(String::from("教务服务自动续接后会话未建立"))
                        }
                    } else {
                        Err(String::from("教务服务自动续接未完成"))
                    };
                    match retry {
                        Ok(events) => events,
                        Err(_) => {
                            if let Some(snapshot) = stale_cache.take() {
                                return self.return_stale_schedule(snapshot);
                            }
                            return self.fail("教务服务已过期，且没有可用的课表缓存");
                        }
                    }
                }
                Err(error) => {
                    if let Some(mut snapshot) = stale_cache.take() {
                        snapshot.status = "stale";
                        snapshot.error =
                            Some(String::from("实时课表暂时不可用，当前显示已验证缓存"));
                        self.semester_schedule_snapshot = Some(snapshot.clone());
                        self.last_error = None;
                        return self.map_semester_schedule_snapshot(&snapshot);
                    }
                    return Err(self.record_error(format!("学期课表读取: {error}")));
                }
            };

            let payload = SemesterScheduleCachePayload {
                account_scope: cache_account_scope(&user.username),
                semester: self.semester.clone(),
                stage: self.stage,
                first_day,
                last_day,
                generated_at: Utc::now(),
                events,
            };
            if !schedule_cache_matches(
                &payload,
                &user.username,
                &self.semester,
                self.stage,
                first_day,
                last_day,
            ) {
                return self.fail("学期课表响应未通过一致性校验");
            }
            // Cache persistence is best effort. It cannot turn a validated
            // live response into an error, but a failed write is observable in
            // logs and the in-memory runtime still prevents repeat requests.
            // The calendar path includes the exact semester; only after that
            // write succeeds do we advance the `auto` recovery index.
            let cache_path = academic_schedule_cache_path(
                &self.cache_path,
                &user.username,
                &payload.semester,
                self.stage,
            );
            let cache = JsonFileCache::<SemesterScheduleCachePayload>::new(
                &cache_path,
                SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION,
                SEMESTER_SCHEDULE_CACHE_SERVICE,
            );
            let cache_written = if let Err(error) = cache.write(&payload) {
                tracing::warn!(
                    target: "thukit::storage",
                    event = "semester_schedule_cache_write_failed",
                    reason = "storage_io",
                    error = %error
                );
                false
            } else {
                true
            };
            if cache_written {
                let index = JsonFileCache::<SemesterScheduleCacheIndexPayload>::new(
                    academic_schedule_cache_index_path_for_account_stage(
                        &self.cache_path,
                        &user.username,
                        self.stage,
                    ),
                    SEMESTER_SCHEDULE_CACHE_INDEX_SCHEMA_VERSION,
                    SEMESTER_SCHEDULE_CACHE_INDEX_SERVICE,
                );
                let index_payload = SemesterScheduleCacheIndexPayload {
                    account_scope: cache_account_scope(&user.username),
                    semester: payload.semester.clone(),
                    stage: self.stage,
                    first_day,
                    last_day,
                    generated_at: payload.generated_at,
                };
                if let Err(error) = index.write(&index_payload) {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "semester_schedule_cache_index_write_failed",
                        reason = "storage_io",
                        error = %error
                    );
                }
            }
            let snapshot = SemesterScheduleSnapshot {
                payload,
                source: "live",
                status: "ready",
                error: None,
            };
            self.semester_schedule_snapshot = Some(snapshot.clone());
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "registrar");
            self.map_semester_schedule_snapshot(&snapshot)
        })
        .await
    }

    fn map_semester_schedule_snapshot(
        &self,
        snapshot: &SemesterScheduleSnapshot,
    ) -> Result<CampusSemesterScheduleDto, String> {
        schedule_editor::apply(self, self.map_semester_schedule_snapshot_raw(snapshot)?)
    }

    fn map_semester_schedule_snapshot_raw(
        &self,
        snapshot: &SemesterScheduleSnapshot,
    ) -> Result<CampusSemesterScheduleDto, String> {
        let (first_day, range) = schedule_cache_teaching_range(&snapshot.payload)
            .ok_or_else(|| String::from("学期课表日期范围无效，请重新加载"))?;
        let last_day = snapshot.payload.last_day;
        let week_count = semester_week_count(first_day, last_day);
        Ok(CampusSemesterScheduleDto {
            semester: snapshot.payload.semester.clone(),
            stage: academic_stage_name(snapshot.payload.stage).to_owned(),
            first_day: first_day.to_string(),
            last_day: last_day.to_string(),
            week_count,
            current_week: current_semester_week(first_day, week_count),
            generated_at: snapshot.payload.generated_at.to_rfc3339(),
            source: snapshot.source.to_owned(),
            status: snapshot.status.to_owned(),
            error: snapshot.error.clone(),
            events: snapshot
                .payload
                .events
                .iter()
                .filter(|event| range.overlaps(event.starts_at, event.ends_at))
                .cloned()
                .map(CampusScheduleDto::from)
                .collect(),
        })
    }

    fn cache_snapshot(payload: SemesterScheduleCachePayload) -> SemesterScheduleSnapshot {
        SemesterScheduleSnapshot {
            payload,
            source: "cache",
            status: "stale",
            error: None,
        }
    }

    pub async fn load_schedule_workspace(
        &mut self,
    ) -> Result<super::schedule::ScheduleWorkspaceDto, String> {
        self.load_schedule_workspace_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_schedule_workspace_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<super::schedule::ScheduleWorkspaceDto, String> {
        schedule_editor::load_with_policy(self, policy).await
    }

    pub fn save_schedule_event(
        &mut self,
        input: super::schedule::ScheduleEditDto,
    ) -> Result<super::schedule::ScheduleWorkspaceDto, String> {
        schedule_editor::edit(self, input)
    }

    pub fn change_schedule_event(
        &mut self,
        event_id: String,
        scope: String,
        action: String,
    ) -> Result<super::schedule::ScheduleWorkspaceDto, String> {
        schedule_editor::action(self, event_id, scope, action)
    }

    pub fn link_schedule_course(
        &mut self,
        event_id: String,
        course_id: Option<String>,
        automatic: bool,
    ) -> Result<super::schedule::ScheduleWorkspaceDto, String> {
        schedule_editor::link(self, event_id, course_id, automatic)
    }

    fn adopt_schedule_cache_context(&mut self, payload: &SemesterScheduleCachePayload) {
        // `auto` may adopt the exact semester and date evidence that was
        // persisted with the previously verified calendar.  An explicit
        // semester remains constrained by schedule_cache_matches_context.
        self.semester = payload.semester.clone();
        self.semester_first_day = Some(payload.first_day);
        self.semester_last_day = Some(payload.last_day);
    }

    fn return_stale_schedule(
        &mut self,
        mut snapshot: SemesterScheduleSnapshot,
    ) -> Result<CampusSemesterScheduleDto, String> {
        snapshot.source = "cache";
        snapshot.status = "stale";
        snapshot.error = Some(String::from("实时课表暂时不可用，当前显示已验证缓存"));
        self.adopt_schedule_cache_context(&snapshot.payload);
        self.semester_schedule_snapshot = Some(snapshot.clone());
        self.last_error = None;
        self.map_semester_schedule_snapshot(&snapshot)
    }

    /// Resolves the exact semester needed for a schedule cache read without
    /// starting an online handoff. The schedule index is the preferred source
    /// because it records the last verified full calendar; the Learn semester
    /// cache is only a compatibility/context fallback for installations that
    /// have not written the new index yet.
    fn resolve_schedule_cache_semester(&mut self, user: &UserIdentity) -> Option<String> {
        if self.semester != AUTO_SEMESTER {
            return Some(self.semester.clone());
        }
        let configured = self.semester_config.trim();
        if configured != AUTO_SEMESTER {
            return Some(configured.to_owned());
        }
        if !self.stage_context_available_for_cache() {
            return None;
        }

        let index = JsonFileCache::<SemesterScheduleCacheIndexPayload>::new(
            academic_schedule_cache_index_path_for_account_stage(
                &self.cache_path,
                &user.username,
                self.stage,
            ),
            SEMESTER_SCHEDULE_CACHE_INDEX_SCHEMA_VERSION,
            SEMESTER_SCHEDULE_CACHE_INDEX_SERVICE,
        );
        if let Ok(Some(envelope)) = index.read() {
            if schedule_cache_index_payload_is_valid(&envelope.payload, &user.username, self.stage)
                && schedule_cache_is_usable(&envelope.payload.generated_at)
            {
                self.semester = envelope.payload.semester.clone();
                self.semester_first_day = Some(envelope.payload.first_day);
                self.semester_last_day = Some(envelope.payload.last_day);
                return Some(envelope.payload.semester);
            }
        }

        self.cache_semester_for_read(user)
    }

    /// Resolves the semester-specific cache key without forcing a live Learn
    /// or Registrar discovery request. The default `auto` mode has no semester
    /// in its filename, so prefer the Registrar-owned account/stage pointer,
    /// then a bounded scan of validated Registrar cache envelopes, and only
    /// then the Learn semester context. None of these local hints proves a
    /// live service session; the caller still performs its normal proof gate.
    fn cache_semester_for_read(&mut self, user: &UserIdentity) -> Option<String> {
        if self.semester != AUTO_SEMESTER {
            return Some(self.semester.clone());
        }
        let configured = self.semester_config.trim();
        if configured != AUTO_SEMESTER {
            return Some(configured.to_owned());
        }
        if !self.stage_context_available_for_cache() {
            return None;
        }

        if let Some(semester) =
            read_registrar_current_semester_cache(&self.cache_path, &user.username, self.stage)
        {
            self.semester = semester.clone();
            return Some(semester);
        }

        if let Some(semester) =
            find_registrar_cache_semester(&self.cache_path, &user.username, self.stage)
        {
            self.semester = semester.clone();
            return Some(semester);
        }

        self.cache_semester_from_learn_cache(user)
    }

    fn cache_semester_from_learn_cache(&mut self, user: &UserIdentity) -> Option<String> {
        let cache = JsonFileCache::<LearnSemesterCachePayload>::new(
            learn_semester_cache_path_for_account_stage(
                &self.cache_path,
                &user.username,
                self.stage,
            ),
            LEARN_CACHE_SCHEMA_VERSION,
            LEARN_SEMESTER_CACHE_SERVICE,
        );
        if let Some(payload) = cache.read().ok().flatten().map(|envelope| envelope.payload) {
            if learn_semester_cache_payload_is_valid(&payload, &user.username, self.stage) {
                self.semester = payload.semester.clone();
                self.semester_first_day = Some(payload.first_day);
                self.semester_last_day = Some(payload.last_day);
                return Some(payload.semester);
            }
        }
        let semester =
            find_learn_course_cache_semester(&self.cache_path, &user.username, self.stage);
        if let Some(semester) = semester.as_ref() {
            self.semester = semester.clone();
        }
        semester
    }

    /// Loads the configured user's read-only Registrar grade report through
    /// the authenticated Rust session and maps it to a safe bridge DTO.
    pub async fn load_grades(&mut self) -> Result<CampusGradeReportDto, String> {
        self.load_grades_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_grades_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<CampusGradeReportDto, String> {
        crate::telemetry::observe("registrar", "load_grades", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            self.apply_reference_academic_stage(&user);
            let mut profile = match self.stage {
                AcademicStage::Undergraduate => {
                    RegistrarGradesProfile::undergraduate(UndergraduateReportKind::FirstDegree)
                }
                AcademicStage::Graduate => RegistrarGradesProfile::graduate(),
            };

            let mut report_kind = match self.stage {
                AcademicStage::Undergraduate => Some("first_degree"),
                AcademicStage::Graduate => None,
            };
            let mut configured_semester = self.cache_semester_for_read(&user);
            let mut cache = configured_semester.as_ref().map(|semester| {
                JsonFileCache::<RegistrarGradesCachePayload>::new(
                    registrar_grades_cache_path(
                        &self.cache_path,
                        &user.username,
                        semester,
                        self.stage,
                        report_kind,
                    ),
                    REGISTRAR_GRADES_CACHE_SCHEMA_VERSION,
                    REGISTRAR_GRADES_CACHE_SERVICE,
                )
            });
            let cached = cache.as_ref().and_then(|cache| match cache.read() {
                Ok(Some(envelope))
                    if configured_semester.as_deref().is_some_and(|semester| {
                        registrar_grades_cache_payload_is_valid(
                            &envelope.payload,
                            &user.username,
                            semester,
                            self.stage,
                            report_kind,
                        )
                    }) =>
                {
                    Some(envelope.payload)
                }
                Ok(Some(_)) | Ok(None) => None,
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "registrar_grades_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                    None
                }
            });
            let cached =
                cached.filter(|payload| registrar_grades_cache_is_usable(&payload.generated_at));

            // Grades are a slow-changing report and the cache has already
            // passed the account, stage, semester, report-kind, and payload
            // checks above.  A fresh verified result must be usable without a
            // new Registrar handoff; otherwise every page opening still
            // performs a live request and the cache only helps after an
            // outage.  The source/status envelope keeps this explicit to the
            // bridge and UI.
            if let Some(payload) = cached.as_ref() {
                let fresh = cache_is_fresh(&payload.generated_at, REGISTRAR_GRADES_CACHE_MAX_AGE);
                if policy == RuntimeReadPolicy::CacheOnly
                    || (fresh && policy != RuntimeReadPolicy::Refresh)
                {
                    self.last_error = None;
                    let cache_note = payload
                        .courses
                        .is_empty()
                        .then(|| String::from("当前显示已验证的空成绩缓存，未发起实时请求"));
                    return Ok(map_grade_cache_payload(
                        payload,
                        "cache",
                        if fresh { "ready" } else { "stale" },
                        cache_note,
                    ));
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }
            let cached = if policy == RuntimeReadPolicy::Refresh {
                None
            } else {
                cached
            };

            let fallback = |payload: &RegistrarGradesCachePayload| {
                map_grade_cache_payload(
                    payload,
                    "cache",
                    if cache_is_fresh(&payload.generated_at, REGISTRAR_GRADES_CACHE_MAX_AGE) {
                        "ready"
                    } else {
                        "stale"
                    },
                    Some(String::from("实时成绩暂时不可用，当前显示已验证缓存")),
                )
            };

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = cached.as_ref() {
                        self.last_error = None;
                        return Ok(fallback(payload));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = cached.as_ref() {
                        self.last_error = None;
                        return Ok(fallback(payload));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
                self.apply_reference_academic_stage(&user);
            }

            // A stale cache gets one bounded live-refresh opportunity while
            // Identity is proven. If the service cannot be rebuilt, retain
            // the explicitly stale report instead of losing offline access.
            if !self.service_session_is_proven(ServiceId::Registrar) {
                if let Err(error) = self
                    .ensure_academic_reader_session(ServiceId::Registrar)
                    .await
                {
                    if let Some(payload) = cached.as_ref() {
                        self.last_error = None;
                        return Ok(fallback(payload));
                    }
                    return Err(error);
                }
            }

            // Registrar establishment is also where an `auto` semester and an
            // ambiguous academic stage become live, verified runtime context.
            // Rebuild the cache path after that proof; otherwise the first live
            // report after an app restart has nowhere safe to be persisted and
            // every subsequent read repeats the network request.
            if self.service_session_is_proven(ServiceId::Registrar) {
                self.apply_reference_academic_stage(&user);
                profile = match self.stage {
                    AcademicStage::Undergraduate => {
                        RegistrarGradesProfile::undergraduate(UndergraduateReportKind::FirstDegree)
                    }
                    AcademicStage::Graduate => RegistrarGradesProfile::graduate(),
                };
                report_kind = match self.stage {
                    AcademicStage::Undergraduate => Some("first_degree"),
                    AcademicStage::Graduate => None,
                };
                configured_semester = self.cache_semester_for_read(&user);
                cache = configured_semester.as_ref().map(|semester| {
                    JsonFileCache::<RegistrarGradesCachePayload>::new(
                        registrar_grades_cache_path(
                            &self.cache_path,
                            &user.username,
                            semester,
                            self.stage,
                            report_kind,
                        ),
                        REGISTRAR_GRADES_CACHE_SCHEMA_VERSION,
                        REGISTRAR_GRADES_CACHE_SERVICE,
                    )
                });
            }

            let Some(source) = self.grades_source.clone() else {
                if let Some(payload) = cached.as_ref() {
                    self.last_error = None;
                    return Ok(fallback(payload));
                }
                if self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Registrar)
                    .state
                    != ServiceSessionState::Anonymous
                {
                    self.invalidate_registrar_session();
                }
                return self.fail("请先完成登录");
            };
            if !self.service_session_is_proven(ServiceId::Registrar) {
                if let Some(payload) = cached.as_ref() {
                    self.last_error = None;
                    return Ok(fallback(payload));
                }
                self.invalidate_registrar_session();
                return self.fail("教务服务会话未建立，请重新建立");
            }
            let report = match self
                .read_registrar_grade_report(source.registrar(), profile)
                .await
            {
                Ok(report) => report,
                Err(error) => {
                    if error.is_session_expired(ServiceId::Registrar) {
                        self.invalidate_registrar_session();
                        if self
                            .refresh_academic_service_after_expiry(ServiceId::Registrar)
                            .await
                            .is_ok()
                        {
                            if let Some(refreshed) = self.grades_source.clone() {
                                match self
                                    .read_registrar_grade_report(refreshed.registrar(), profile)
                                    .await
                                {
                                    Ok(report) => report,
                                    Err(retry_error) => {
                                        if retry_error.is_session_expired(ServiceId::Registrar) {
                                            self.invalidate_service_session(ServiceId::Registrar);
                                        }
                                        if let Some(payload) = cached.as_ref() {
                                            self.last_error = None;
                                            return Ok(fallback(payload));
                                        }
                                        return self.fail(
                                            "教务服务自动续接后仍未通过验证，请稍后手动重试",
                                        );
                                    }
                                }
                            } else {
                                if let Some(payload) = cached.as_ref() {
                                    self.last_error = None;
                                    return Ok(fallback(payload));
                                }
                                return self.fail("教务服务自动续接后会话未建立");
                            }
                        } else {
                            if let Some(payload) = cached.as_ref() {
                                self.last_error = None;
                                return Ok(fallback(payload));
                            }
                            return self.fail("教务服务已过期，自动续接未完成");
                        }
                    } else {
                        if let Some(payload) = cached.as_ref() {
                            self.last_error = None;
                            return Ok(fallback(payload));
                        }
                        return Err(self.record_error(error));
                    }
                }
            };
            let mut mapped = CampusGradeReportDto::from(report);
            let generated_at = Utc::now();
            if let Some(semester) = configured_semester.as_deref() {
                if cache_semester_is_safe(semester) {
                    let payload = RegistrarGradesCachePayload {
                        account_scope: cache_account_scope(&user.username),
                        semester: semester.to_owned(),
                        stage: self.stage,
                        report_kind: mapped.report_kind.clone(),
                        generated_at,
                        courses: mapped.courses.clone(),
                    };
                    if registrar_grades_cache_payload_is_valid(
                        &payload,
                        &user.username,
                        semester,
                        self.stage,
                        report_kind,
                    ) {
                        if let Some(cache) = cache.as_ref() {
                            match cache.write(&payload) {
                                Ok(()) => persist_registrar_current_semester_cache(
                                    &self.cache_path,
                                    &user.username,
                                    self.stage,
                                    semester,
                                    generated_at,
                                ),
                                Err(error) => {
                                    tracing::warn!(
                                        target: "thukit::storage",
                                        event = "registrar_grades_cache_write_failed",
                                        reason = "storage_io",
                                        error = %error
                                    );
                                }
                            }
                        }
                    }
                }
            }
            mapped.generated_at = Some(generated_at.to_rfc3339());
            mapped.source = Some("live".to_owned());
            mapped.status = Some("ready".to_owned());
            mapped.error = None;
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "registrar");
            Ok(mapped)
        })
        .await
    }

    /// Loads the active and expired announcements for one real Learn course.
    /// The course identifier is validated by the Learn announcement adapter;
    /// no INFO news fallback or empty-success conversion is allowed.
    pub async fn load_learn_courses(&mut self) -> Result<LearnCourseListDto, String> {
        self.load_learn_courses_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_learn_courses_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<LearnCourseListDto, String> {
        self.read_learn_courses(policy).await
    }

    async fn read_learn_courses(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<LearnCourseListDto, String> {
        crate::telemetry::observe("learn", "load_learn_courses", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            self.apply_reference_academic_stage(&user);

            // A stage must be proven before a disk cache can be reused.  For
            // the normal numeric student-id path this is resolved before the
            // first academic handoff; an ambiguous username or an explicit
            // selection still requires the stage-specific Registrar proof.
            let mut stale_cache: Option<LearnCourseListCachePayload> = None;
            if policy != RuntimeReadPolicy::Refresh && self.stage_context_available_for_cache() {
                let configured_semester = self.semester_config.trim();

                // `auto` does not yet know the semester-derived course-cache
                // path after a process restart.  The current-semester cache
                // is the account+stage index that safely supplies it.
                if self.semester == AUTO_SEMESTER {
                    let semester_cache = JsonFileCache::<LearnSemesterCachePayload>::new(
                        learn_semester_cache_path_for_account_stage(
                            &self.cache_path,
                            &user.username,
                            self.stage,
                        ),
                        LEARN_CACHE_SCHEMA_VERSION,
                        LEARN_SEMESTER_CACHE_SERVICE,
                    );
                    if let Ok(Some(envelope)) = semester_cache.read() {
                        let payload_matches = learn_semester_cache_payload_is_valid(
                            &envelope.payload,
                            &user.username,
                            self.stage,
                        );
                        let configured_semester_is_available = configured_semester == AUTO_SEMESTER
                            || envelope
                                .payload
                                .available_semesters
                                .iter()
                                .any(|semester| semester == configured_semester);
                        if payload_matches && configured_semester_is_available {
                            self.semester = if configured_semester == AUTO_SEMESTER {
                                envelope.payload.semester.clone()
                            } else {
                                configured_semester.to_owned()
                            };
                            if self.semester == envelope.payload.semester {
                                self.semester_first_day = Some(envelope.payload.first_day);
                                self.semester_last_day = Some(envelope.payload.last_day);
                            }
                        }
                    }
                    if self.semester == AUTO_SEMESTER {
                        if let Some(semester) = find_learn_course_cache_semester(
                            &self.cache_path,
                            &user.username,
                            self.stage,
                        ) {
                            self.semester = semester;
                        }
                    }
                }

                if self.semester != AUTO_SEMESTER
                    && crate::learn::validate_semester_id(&self.semester).is_ok()
                {
                    let course_cache = JsonFileCache::<LearnCourseListCachePayload>::new(
                        learn_course_list_cache_path(
                            &self.cache_path,
                            &user.username,
                            &self.semester,
                            self.stage,
                        ),
                        LEARN_CACHE_SCHEMA_VERSION,
                        LEARN_COURSE_LIST_CACHE_SERVICE,
                    );
                    match course_cache.read() {
                        Ok(Some(envelope))
                            if learn_course_list_cache_payload_is_valid(
                                &envelope.payload,
                                &user.username,
                                &self.semester,
                                self.stage,
                            ) =>
                        {
                            let payload = envelope.payload;
                            let fresh = learn_cache_is_fresh(&payload.generated_at);
                            let usable = fresh || learn_course_cache_is_usable(&payload.generated_at);
                            if usable
                                && (policy == RuntimeReadPolicy::CacheOnly
                                    || (fresh && policy != RuntimeReadPolicy::Refresh))
                            {
                                self.last_error = None;
                                return Ok(self.map_learn_course_list_cache(
                                    &payload,
                                    "cache",
                                    if fresh { "ready" } else { "stale" },
                                    None,
                                ));
                            }
                            if usable {
                                stale_cache = Some(payload);
                            }
                        }
                        Ok(Some(_)) | Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(
                                target: "thukit::storage",
                                event = "learn_course_cache_read_failed",
                                reason = "cache_unavailable",
                                error = %error
                            );
                        }
                    }
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }

            // Do not turn an expired Identity into an unsolicited live Learn
            // handoff when a validated stale course list can already be
            // rendered.  An explicit private-vault opt-in gets one bounded
            // Rust-owned identity recovery first; a cache miss still crosses
            // the live Identity boundary below.
            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(self.map_learn_course_list_cache(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时课程列表暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(self.map_learn_course_list_cache(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时课程列表暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
                self.apply_reference_academic_stage(&user);
            }

            // A stale cache is useful during an outage, but a live course
            // list remains preferable whenever the Learn proof can be built.
            // Establishment is performed by Rust here so the Flutter caller
            // does not have to decide whether a handoff is necessary.
            if !self.service_session_is_proven(ServiceId::Learn) {
                if let Err(error) = self.ensure_academic_reader_session(ServiceId::Learn).await {
                    if let Some(payload) = stale_cache.take().filter(|payload| {
                        payload.semester == self.semester && payload.stage == self.stage
                    }) {
                        return Ok(self.map_learn_course_list_cache(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时课程列表暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
            }

            let Some(source) = self.learn_source.clone() else {
                if let Some(payload) = stale_cache.take().filter(|payload| {
                    payload.semester == self.semester && payload.stage == self.stage
                }) {
                    return Ok(self.map_learn_course_list_cache(
                        &payload,
                        "cache",
                        "stale",
                        Some("实时课程列表暂时不可用，当前显示已验证缓存".to_owned()),
                    ));
                }
                return self.fail("学习平台服务会话未建立，请重新建立");
            };

            let records = match self.fetch_live_learn_course_records(&source).await {
                Ok(records) => records,
                Err(error) => {
                    if error.is_session_expired(ServiceId::Learn) {
                        self.invalidate_learn_session();
                        if self
                            .refresh_academic_service_after_expiry(ServiceId::Learn)
                            .await
                            .is_ok()
                        {
                            if let Some(refreshed) = self.learn_source.clone() {
                                match self.fetch_live_learn_course_records(&refreshed).await {
                                    Ok(records) => records,
                                    Err(retry_error) => {
                                        if retry_error.is_session_expired(ServiceId::Learn) {
                                            self.invalidate_service_session(ServiceId::Learn);
                                        }
                                        if let Some(payload) =
                                            stale_cache.take().filter(|payload| {
                                                payload.semester == self.semester
                                                    && payload.stage == self.stage
                                            })
                                        {
                                            return Ok(self.map_learn_course_list_cache(
                                                &payload,
                                                "cache",
                                                "stale",
                                                Some(
                                                    "实时课程列表暂时不可用，当前显示已验证缓存"
                                                        .to_owned(),
                                                ),
                                            ));
                                        }
                                        return self.fail(
                                            "学习平台自动续接后仍未通过验证，请稍后手动重试",
                                        );
                                    }
                                }
                            } else {
                                return self.fail("学习平台自动续接后会话未建立");
                            }
                        } else if let Some(payload) = stale_cache.take().filter(|payload| {
                            payload.semester == self.semester && payload.stage == self.stage
                        }) {
                            return Ok(self.map_learn_course_list_cache(
                                &payload,
                                "cache",
                                "stale",
                                Some("实时课程列表暂时不可用，当前显示已验证缓存".to_owned()),
                            ));
                        } else {
                            return self.fail("学习平台已过期，自动续接未完成");
                        }
                    } else if let Some(payload) = stale_cache.take().filter(|payload| {
                        payload.semester == self.semester && payload.stage == self.stage
                    }) {
                        return Ok(self.map_learn_course_list_cache(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时课程列表暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    } else {
                        return Err(self.record_error(format!("learn course list: {error}")));
                    }
                }
            };
            let mut seen = HashSet::new();
            let courses = records
                .iter()
                .filter_map(|record| map_learn_course(record, &self.semester))
                .filter(|course| seen.insert(course.course_id.clone()))
                .collect::<Vec<_>>();

            if !records.is_empty() && courses.is_empty() {
                return self.fail("网络学堂课程响应未提供可用的真实课程 ID");
            }

            self.learn_course_ids = courses
                .iter()
                .map(|course| course.course_id.clone())
                .collect();
            self.learn_homework.clear();
            self.learn_course_records = Some(records);
            let payload = LearnCourseListCachePayload {
                account_scope: cache_account_scope(&user.username),
                semester: self.semester.clone(),
                stage: self.stage,
                generated_at: Utc::now(),
                courses,
            };
            if self.stage_context_available_for_cache()
                && learn_course_list_cache_payload_is_valid(
                    &payload,
                    &user.username,
                    &self.semester,
                    self.stage,
                )
            {
                let cache = JsonFileCache::<LearnCourseListCachePayload>::new(
                    learn_course_list_cache_path(
                        &self.cache_path,
                        &user.username,
                        &self.semester,
                        self.stage,
                    ),
                    LEARN_CACHE_SCHEMA_VERSION,
                    LEARN_COURSE_LIST_CACHE_SERVICE,
                );
                if let Err(error) = cache.write(&payload) {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "learn_course_cache_write_failed",
                        reason = "storage_io",
                        error = %error
                    );
                }
            }
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "learn");
            Ok(self.map_learn_course_list_cache(&payload, "live", "ready", None))
        })
        .await
    }

    fn map_learn_course_list_cache(
        &mut self,
        payload: &LearnCourseListCachePayload,
        source: &str,
        status: &str,
        error: Option<String>,
    ) -> LearnCourseListDto {
        if source == "cache" {
            self.adopt_learn_course_cache_payload(payload);
        }
        LearnCourseListDto {
            semester: payload.semester.clone(),
            stage: academic_stage_name(payload.stage).to_owned(),
            generated_at: payload.generated_at.to_rfc3339(),
            source: source.to_owned(),
            status: status.to_owned(),
            error,
            courses: payload.courses.clone(),
        }
    }

    fn adopt_learn_course_cache_payload(&mut self, payload: &LearnCourseListCachePayload) {
        // The payload has already passed the account/stage/semester cache
        // validation at the caller.  Keep the in-memory context in lockstep
        // with the envelope so a following announcement read can use the
        // cached course ids without recursively trying to rebuild Learn.
        self.semester = payload.semester.clone();
        self.stage = payload.stage;
        self.stage_detected = true;
        self.learn_course_ids = payload
            .courses
            .iter()
            .map(|course| course.course_id.clone())
            .collect();
        self.learn_homework.clear();
        self.learn_course_records = None;
    }

    /// Loads the real course-file metadata list through the current Learn
    /// session. No raw file identifier or download URL crosses the bridge.
    pub async fn load_learn_files(
        &mut self,
        course_id: String,
    ) -> Result<LearnFileListDto, String> {
        crate::telemetry::observe(
            "learn",
            "load_learn_files",
            learn_files_runtime::read(self, course_id),
        )
        .await
    }

    /// Reads categories independently so a category endpoint failure cannot
    /// turn a previously verified course-file list into an empty result.
    pub async fn load_learn_file_categories(
        &mut self,
        course_id: String,
    ) -> Result<LearnFileCategoryListDto, String> {
        crate::telemetry::observe(
            "learn",
            "load_learn_file_categories",
            learn_files_runtime::read_categories(self, course_id),
        )
        .await
    }

    /// Reads discussion topics for one real course from the current Learn
    /// session. Upstream topic/board IDs remain backend-private.
    pub async fn load_learn_discussions(
        &mut self,
        course_id: String,
    ) -> Result<LearnDiscussionListDto, String> {
        crate::telemetry::observe(
            "learn",
            "load_learn_discussions",
            learn_discussions_runtime::read(self, course_id),
        )
        .await
    }

    /// Saves one currently listed course file through the proven Learn Cookie
    /// jar. The destination is chosen by the OS save dialog in Flutter.
    pub async fn download_learn_file(
        &mut self,
        course_id: String,
        file_id: String,
        output_path: String,
    ) -> Result<LearnFileDownloadDto, String> {
        crate::telemetry::observe(
            "learn",
            "download_learn_file",
            learn_file_download_runtime::save(self, course_id, file_id, output_path),
        )
        .await
    }

    /// Validation consumes the binary response in memory-free fashion and
    /// records only a byte count; it never writes a downloaded campus file.
    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub async fn probe_learn_file_download(
        &mut self,
        course_id: String,
        file_id: String,
    ) -> Result<u64, String> {
        crate::telemetry::observe(
            "learn",
            "probe_learn_file_download",
            learn_file_download_runtime::probe(self, course_id, file_id),
        )
        .await
    }

    /// Reads the current and following term timeline from the proven Learn
    /// session. Course-list caches cannot authorize or substitute this read.
    pub async fn load_learn_term_calendar(&mut self) -> Result<LearnTermCalendarDto, String> {
        crate::telemetry::observe(
            "learn",
            "load_learn_term_calendar",
            learn_calendar_runtime::read(self),
        )
        .await
    }

    /// Reads the published school calendar through the shared throttled Rust
    /// transport. A Learn capability is required by the service workspace,
    /// while the fixed campus-app endpoint itself is public.
    pub async fn load_school_calendar(
        &mut self,
        year: Option<u32>,
        semester: String,
        language: String,
    ) -> Result<SchoolCalendarDto, String> {
        crate::telemetry::observe(
            "learn",
            "load_school_calendar",
            school_calendar_runtime::read(self, year, semester, language),
        )
        .await
    }

    pub async fn load_learn_homework(
        &mut self,
        course_id: String,
    ) -> Result<LearnHomeworkListDto, String> {
        crate::telemetry::observe(
            "learn",
            "load_learn_homework",
            learn_homework_runtime::list(self, course_id),
        )
        .await
    }

    pub async fn load_learn_homework_detail(
        &mut self,
        selector: String,
    ) -> Result<LearnHomeworkDetailDto, String> {
        crate::telemetry::observe(
            "learn",
            "load_learn_homework_detail",
            learn_homework_runtime::detail(self, selector),
        )
        .await
    }

    /// Loads the active and expired announcements for one real Learn course
    /// with a source-aware durable cache. Fresh metadata is served before any
    /// Learn handoff; a bounded stale list is returned only when the live
    /// service cannot be established or its read is unavailable. The durable
    /// list intentionally omits announcement bodies, which remain live-only.
    pub async fn load_learn_announcement_list(
        &mut self,
        course_id: String,
    ) -> Result<LearnAnnouncementListDto, String> {
        self.load_learn_announcement_list_with_policy(
            course_id,
            RuntimeReadPolicy::PreferFreshCache,
        )
        .await
    }

    pub async fn load_learn_announcement_list_with_policy(
        &mut self,
        course_id: String,
        policy: RuntimeReadPolicy,
    ) -> Result<LearnAnnouncementListDto, String> {
        crate::telemetry::observe("learn", "load_learn_announcements", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let course_id = course_id.trim().to_owned();
            if course_id.is_empty() || course_id.chars().any(char::is_control) {
                return self.fail("网络学堂课程 ID 无效");
            }

            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            self.apply_reference_academic_stage(&user);

            let mut stale_cache = None;
            if self.stage_context_available_for_cache() {
                // Explicit semesters use their deterministic account-scoped
                // path.  In `auto` mode there may be no Learn semester index
                // left after a process restart, so scan only normalized cache
                // envelopes and derive the semester from a matching
                // account/stage/course announcement payload.  The helper
                // rejects other accounts, stages, malformed envelopes, and
                // caches outside the bounded stale window.
                let configured_semester = (self.semester != AUTO_SEMESTER
                    && crate::learn::validate_semester_id(&self.semester).is_ok())
                .then(|| self.semester.clone());
                let cached_payload = if let Some(semester) = configured_semester.as_deref() {
                    let cache = JsonFileCache::<LearnAnnouncementCachePayload>::new(
                        learn_announcement_cache_path(
                            &self.cache_path,
                            &user.username,
                            semester,
                            self.stage,
                            &course_id,
                        ),
                        LEARN_ANNOUNCEMENT_CACHE_SCHEMA_VERSION,
                        LEARN_ANNOUNCEMENT_CACHE_SERVICE,
                    );
                    match cache.read() {
                        Ok(Some(envelope))
                            if learn_announcement_cache_payload_is_valid(
                                &envelope.payload,
                                &user.username,
                                semester,
                                self.stage,
                                &course_id,
                            ) && learn_announcement_cache_is_usable(
                                &envelope.payload.generated_at,
                            ) =>
                        {
                            Some(envelope.payload)
                        }
                        Ok(Some(_)) | Ok(None) => None,
                        Err(error) => {
                            tracing::warn!(
                                target: "thukit::storage",
                                event = "learn_announcement_cache_read_failed",
                                reason = "cache_unavailable",
                                error = %error
                            );
                            None
                        }
                    }
                } else {
                    find_learn_announcement_cache(
                        &self.cache_path,
                        &user.username,
                        self.stage,
                        None,
                        Some(&course_id),
                    )
                };

                if let Some(payload) = cached_payload {
                    if self.semester == AUTO_SEMESTER {
                        // The payload was written only after a real Learn
                        // course id and semester had been validated.  Adopt
                        // that exact context; never infer a semester from the
                        // current date or from the caller's course id.
                        self.semester = payload.semester.clone();
                    }
                    let fresh = learn_announcement_cache_is_fresh(&payload.generated_at);
                    if policy == RuntimeReadPolicy::CacheOnly
                        || (fresh && policy != RuntimeReadPolicy::Refresh)
                    {
                        self.last_error = None;
                        return Ok(map_learn_announcement_cache(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != RuntimeReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_learn_announcement_cache(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_learn_announcement_cache(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
                self.apply_reference_academic_stage(&user);
            }

            // A cache envelope written by this reader already contains the
            // account, stage, semester, and real course ID that were proved
            // when it was created.  Let that envelope serve a fresh/stale
            // metadata read after restart; requiring the live course list
            // first would turn a catalog-advertised cache capability back
            // into an unsolicited Learn handoff.  A cache miss still crosses
            // the live course-list boundary below before any announcement
            // request is sent.
            if stale_cache.is_none()
                && !self
                    .learn_course_ids
                    .iter()
                    .any(|known_id| known_id == &course_id)
            {
                match self.load_learn_courses().await {
                    Ok(course_list) => {
                        if !course_list
                            .courses
                            .iter()
                            .any(|course| course.course_id == course_id)
                        {
                            return self.fail("网络学堂课程不在当前真实课程列表中");
                        }
                    }
                    Err(error) => {
                        // A stale announcement envelope is already bound to
                        // this account, stage, semester, and real course id.
                        // If the live course-list handoff is unavailable, it
                        // remains a safe offline result; the error must still
                        // be visible in the source-aware DTO.
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_learn_announcement_cache(
                                &payload,
                                "cache",
                                "stale",
                                Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                            ));
                        }
                        return Err(error);
                    }
                }
            }

            if !self.service_session_is_proven(ServiceId::Learn) {
                if let Err(error) = self.ensure_academic_reader_session(ServiceId::Learn).await {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_learn_announcement_cache(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
            }
            let Some(source) = self.learn_source.clone() else {
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_learn_announcement_cache(
                        &payload,
                        "cache",
                        "stale",
                        Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                    ));
                }
                return self.fail("学习平台服务会话未建立，请重新建立");
            };
            if !self.service_session_is_proven(ServiceId::Learn) {
                self.invalidate_learn_session();
                return self.fail("学习平台服务会话未建立，请重新建立");
            }
            let announcements = match source.list_learn_announcements(&course_id).await {
                Ok(announcements) => announcements,
                Err(error) => {
                    if error.is_session_expired(ServiceId::Learn) {
                        self.invalidate_learn_session();
                        if self
                            .refresh_academic_service_after_expiry(ServiceId::Learn)
                            .await
                            .is_ok()
                        {
                            let courses = self.load_learn_courses().await;
                            if let Ok(courses) = courses {
                                if !courses
                                    .courses
                                    .iter()
                                    .any(|course| course.course_id == course_id)
                                {
                                    return self.fail("网络学堂课程不在自动续接后的真实课程列表中");
                                }
                            } else if let Some(payload) = stale_cache.take() {
                                self.last_error = None;
                                return Ok(map_learn_announcement_cache(
                                    &payload,
                                    "cache",
                                    "stale",
                                    Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                                ));
                            }
                            if let Some(refreshed) = self.learn_source.clone() {
                                match refreshed.list_learn_announcements(&course_id).await {
                                    Ok(announcements) => announcements,
                                    Err(retry_error) => {
                                        if retry_error.is_session_expired(ServiceId::Learn) {
                                            self.invalidate_service_session(ServiceId::Learn);
                                        }
                                        if let Some(payload) = stale_cache.take() {
                                            self.last_error = None;
                                            return Ok(map_learn_announcement_cache(
                                                &payload,
                                                "cache",
                                                "stale",
                                                Some(
                                                    "实时公告暂时不可用，当前显示已验证过期缓存"
                                                        .to_owned(),
                                                ),
                                            ));
                                        }
                                        return self.fail(
                                            "网络学堂自动续接后仍未通过验证，请稍后手动重试",
                                        );
                                    }
                                }
                            } else if let Some(payload) = stale_cache.take() {
                                self.last_error = None;
                                return Ok(map_learn_announcement_cache(
                                    &payload,
                                    "cache",
                                    "stale",
                                    Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                                ));
                            } else {
                                return self.fail("学习平台自动续接后会话未建立");
                            }
                        } else {
                            if let Some(payload) = stale_cache.take() {
                                self.last_error = None;
                                return Ok(map_learn_announcement_cache(
                                    &payload,
                                    "cache",
                                    "stale",
                                    Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                                ));
                            }
                            return self.fail("学习平台已过期，自动续接未完成");
                        }
                    } else {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_learn_announcement_cache(
                                &payload,
                                "cache",
                                "stale",
                                Some("实时公告暂时不可用，当前显示已验证过期缓存".to_owned()),
                            ));
                        }
                        return Err(self.record_error(format!("网络学堂公告: {error}")));
                    }
                }
            };
            let announcements = announcements
                .into_iter()
                .map(map_learn_announcement)
                .collect::<Vec<_>>();
            let generated_at = Utc::now();
            let payload = LearnAnnouncementCachePayload {
                account_scope: cache_account_scope(&user.username),
                semester: self.semester.clone(),
                stage: self.stage,
                course_id: course_id.clone(),
                generated_at,
                announcements: announcements
                    .iter()
                    .map(|announcement| LearnAnnouncementCacheRecord {
                        course_id: announcement.course_id.clone(),
                        announcement_id: announcement.announcement_id.clone(),
                        title: announcement.title.clone(),
                        publisher: announcement.publisher.clone(),
                        published_at: announcement.published_at.clone(),
                        expires_at: announcement.expires_at.clone(),
                        read: announcement.read,
                        important: announcement.important,
                        favorited: announcement.favorited,
                        expired: announcement.expired,
                    })
                    .collect(),
            };
            if learn_announcement_cache_payload_is_valid(
                &payload,
                &user.username,
                &self.semester,
                self.stage,
                &course_id,
            ) {
                let cache = JsonFileCache::<LearnAnnouncementCachePayload>::new(
                    learn_announcement_cache_path(
                        &self.cache_path,
                        &user.username,
                        &self.semester,
                        self.stage,
                        &course_id,
                    ),
                    LEARN_ANNOUNCEMENT_CACHE_SCHEMA_VERSION,
                    LEARN_ANNOUNCEMENT_CACHE_SERVICE,
                );
                if let Err(error) = cache.write(&payload) {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "learn_announcement_cache_write_failed",
                        reason = "storage_io",
                        error = %error
                    );
                }
            }
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "learn");
            Ok(LearnAnnouncementListDto {
                course_id,
                generated_at: generated_at.to_rfc3339(),
                source: "live".to_owned(),
                status: "ready".to_owned(),
                error: None,
                announcements,
            })
        })
        .await
    }

    /// Compatibility method for older bridge consumers. Production Flutter
    /// uses `load_learn_announcement_list` so cache provenance is preserved.
    pub async fn load_learn_announcements(
        &mut self,
        course_id: String,
    ) -> Result<Vec<LearnAnnouncementDto>, String> {
        Ok(self
            .load_learn_announcement_list(course_id)
            .await?
            .announcements)
    }

    /// Loads examinations through the authenticated, stage-bound Registrar
    /// session: the undergraduate exam page or graduate teaching calendar.
    ///
    /// The confirmed page is a complete HTML table request and has no proven
    /// `start_date`/`end_date` query or filtering semantics. The two arguments
    /// remain in the bridge for compatibility with the earlier API shape, but
    /// any non-empty value is rejected before a request is sent. Rust chooses
    /// the undergraduate page or the complete, verified graduate term window;
    /// a caller cannot replace this with an arbitrary day or guessed endpoint.
    pub async fn load_exams(
        &mut self,
        start_date: String,
        end_date: String,
    ) -> Result<CampusExamReportDto, String> {
        self.load_exams_with_policy(start_date, end_date, RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_exams_with_policy(
        &mut self,
        start_date: String,
        end_date: String,
        policy: RuntimeReadPolicy,
    ) -> Result<CampusExamReportDto, String> {
        crate::telemetry::observe("registrar", "load_exams", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            if !start_date.trim().is_empty() || !end_date.trim().is_empty() {
                return self.fail("考试页面没有已确认的日期筛选语义，请使用空日期读取完整页面");
            }

            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            self.apply_reference_academic_stage(&user);
            let stage = self.stage;
            let mut configured_semester = self.cache_semester_for_read(&user);
            let mut cache = configured_semester.as_ref().map(|semester| {
                JsonFileCache::<RegistrarExamsCachePayload>::new(
                    registrar_exams_cache_path(&self.cache_path, &user.username, semester, stage),
                    REGISTRAR_EXAMS_CACHE_SCHEMA_VERSION,
                    graduate_exams::cache_service(stage),
                )
            });
            let cached = cache.as_ref().and_then(|cache| match cache.read() {
                Ok(Some(envelope))
                    if configured_semester.as_deref().is_some_and(|semester| {
                        registrar_exams_cache_payload_is_valid(
                            &envelope.payload,
                            &user.username,
                            semester,
                            stage,
                        )
                    }) =>
                {
                    Some(envelope.payload)
                }
                Ok(Some(_)) | Ok(None) => None,
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "registrar_exams_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                    None
                }
            });
            let cached =
                cached.filter(|payload| registrar_exams_cache_is_usable(&payload.generated_at));
            if let Some(payload) = cached.as_ref() {
                let fresh = cache_is_fresh(&payload.generated_at, REGISTRAR_EXAMS_CACHE_MAX_AGE);
                if policy == RuntimeReadPolicy::CacheOnly
                    || (fresh && policy != RuntimeReadPolicy::Refresh)
                {
                    self.last_error = None;
                    return Ok(map_exam_cache_payload(
                        payload,
                        "cache",
                        if fresh { "ready" } else { "stale" },
                        None,
                    ));
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }
            let cached = if policy == RuntimeReadPolicy::Refresh {
                None
            } else {
                cached
            };
            let fallback = |payload: &RegistrarExamsCachePayload| {
                map_exam_cache_payload(
                    payload,
                    "cache",
                    if cache_is_fresh(&payload.generated_at, REGISTRAR_EXAMS_CACHE_MAX_AGE) {
                        "ready"
                    } else {
                        "stale"
                    },
                    Some(String::from("实时考试安排暂时不可用，当前显示已验证缓存")),
                )
            };

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = cached.as_ref() {
                        self.last_error = None;
                        return Ok(fallback(payload));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = cached.as_ref() {
                        self.last_error = None;
                        return Ok(fallback(payload));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
                self.apply_reference_academic_stage(&user);
            }

            // Give a stale report one bounded Registrar refresh opportunity;
            // preserve it if that live attempt cannot be completed.
            if !self.service_session_is_proven(ServiceId::Registrar) {
                if let Err(error) = self
                    .ensure_academic_reader_session(ServiceId::Registrar)
                    .await
                {
                    if let Some(payload) = cached.as_ref() {
                        self.last_error = None;
                        return Ok(fallback(payload));
                    }
                    return Err(error);
                }
            }

            // The live Registrar handoff can resolve both the actual semester
            // and the academic stage. Re-read that verified context before
            // constructing the write path for the first live exam report.
            if self.service_session_is_proven(ServiceId::Registrar) {
                self.apply_reference_academic_stage(&user);
                if self.stage != stage {
                    return self.fail("考试查询的学业阶段已变化，请重新读取");
                }
                configured_semester = self.cache_semester_for_read(&user);
                cache = configured_semester.as_ref().map(|semester| {
                    JsonFileCache::<RegistrarExamsCachePayload>::new(
                        registrar_exams_cache_path(
                            &self.cache_path,
                            &user.username,
                            semester,
                            stage,
                        ),
                        REGISTRAR_EXAMS_CACHE_SCHEMA_VERSION,
                        graduate_exams::cache_service(stage),
                    )
                });
            }

            let Some(source) = self.grades_source.clone() else {
                if let Some(payload) = cached.as_ref() {
                    self.last_error = None;
                    return Ok(fallback(payload));
                }
                if self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Registrar)
                    .state
                    != ServiceSessionState::Anonymous
                {
                    self.invalidate_registrar_session();
                }
                return self.fail("请先完成登录");
            };
            if !self.service_session_is_proven(ServiceId::Registrar) {
                if let Some(payload) = cached.as_ref() {
                    self.last_error = None;
                    return Ok(fallback(payload));
                }
                self.invalidate_registrar_session();
                return self.fail("教务服务会话未建立，请重新建立");
            }

            let calendar_window = if stage == AcademicStage::Graduate {
                Some(
                    self.semester_first_day
                        .zip(self.semester_last_day)
                        .filter(|(first, last)| first <= last && (*last - *first).num_days() <= 370)
                        .ok_or_else(|| String::from("研究生考试查询的完整学期日期范围未确认"))?,
                )
            } else {
                None
            };
            let exam_semester = self.semester.clone();
            let mapped =
                match graduate_exams::read_report(&source, stage, calendar_window, &exam_semester)
                    .await
                {
                    Ok(records) => records,
                    Err(error) => {
                        if error.is_session_expired(ServiceId::Registrar) {
                            self.invalidate_registrar_session();
                            if stage == AcademicStage::Undergraduate {
                                // The undergraduate exam page is a single
                                // Registrar read. Do not turn its auth failure
                                // into an unrelated Identity/Learn refresh.
                                if let Some(payload) = cached.as_ref() {
                                    self.last_error = None;
                                    return Ok(fallback(payload));
                                }
                                return self.fail("教务服务会话已过期，请重新读取");
                            }
                            if self
                                .refresh_academic_service_after_expiry(ServiceId::Registrar)
                                .await
                                .is_ok()
                            {
                                if let Some(refreshed) = self.grades_source.clone() {
                                    match graduate_exams::read_report(
                                        &refreshed,
                                        stage,
                                        calendar_window,
                                        &exam_semester,
                                    )
                                    .await
                                    {
                                        Ok(records) => records,
                                        Err(retry_error) => {
                                            if retry_error.is_session_expired(ServiceId::Registrar)
                                            {
                                                self.invalidate_service_session(
                                                    ServiceId::Registrar,
                                                );
                                            }
                                            if let Some(payload) = cached.as_ref() {
                                                self.last_error = None;
                                                return Ok(fallback(payload));
                                            }
                                            return self.fail(
                                                "教务服务自动续接后仍未通过验证，请稍后手动重试",
                                            );
                                        }
                                    }
                                } else {
                                    if let Some(payload) = cached.as_ref() {
                                        self.last_error = None;
                                        return Ok(fallback(payload));
                                    }
                                    return self.fail("教务服务自动续接后会话未建立");
                                }
                            } else {
                                if let Some(payload) = cached.as_ref() {
                                    self.last_error = None;
                                    return Ok(fallback(payload));
                                }
                                return self.fail("教务服务已过期，自动续接未完成");
                            }
                        } else {
                            if let Some(payload) = cached.as_ref() {
                                self.last_error = None;
                                return Ok(fallback(payload));
                            }
                            return Err(self.record_error(format!("registrar exams: {error}")));
                        }
                    }
                };
            let generated_at = Utc::now();
            if let Some(semester) = configured_semester.as_deref() {
                if cache_semester_is_safe(semester) {
                    let payload = RegistrarExamsCachePayload {
                        account_scope: cache_account_scope(&user.username),
                        semester: semester.to_owned(),
                        stage,
                        generated_at,
                        calendar_window,
                        exams: mapped.exams.clone(),
                    };
                    if registrar_exams_cache_payload_is_valid(
                        &payload,
                        &user.username,
                        semester,
                        stage,
                    ) {
                        if let Some(cache) = cache.as_ref() {
                            match cache.write(&payload) {
                                Ok(()) => persist_registrar_current_semester_cache(
                                    &self.cache_path,
                                    &user.username,
                                    stage,
                                    semester,
                                    generated_at,
                                ),
                                Err(error) => {
                                    tracing::warn!(
                                        target: "thukit::storage",
                                        event = "registrar_exams_cache_write_failed",
                                        reason = "storage_io",
                                        error = %error
                                    );
                                }
                            }
                        }
                    }
                }
            }
            let mut mapped = mapped;
            mapped.generated_at = Some(generated_at.to_rfc3339());
            mapped.source = Some("live".to_owned());
            mapped.status = Some("ready".to_owned());
            mapped.error = None;
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "registrar");
            Ok(mapped)
        })
        .await
    }

    /// Loads one real INFO portal news page through the authenticated INFO
    /// WebVPN session.  This is intentionally a Rust-owned request: Flutter
    /// supplies paging/filter inputs and receives only normalized records.
    async fn fetch_info_news_list_once(
        adapter: &InfoSessionAdapter,
        coordinator: &SessionCoordinator,
        page: u32,
        page_size: u32,
        source_id: Option<&str>,
        channel_id: Option<&str>,
    ) -> Result<NewsPage, InfoSessionError> {
        adapter
            .fetch_news_list(coordinator, page, page_size, source_id, channel_id)
            .await
    }

    async fn search_info_news_once(
        adapter: &InfoSessionAdapter,
        coordinator: &SessionCoordinator,
        input: &NewsSearchInput,
    ) -> Result<NewsPage, InfoSessionError> {
        adapter.search_news(coordinator, input).await
    }

    async fn fetch_info_news_detail_once(
        adapter: &InfoSessionAdapter,
        coordinator: &SessionCoordinator,
        article_id_or_link: &str,
    ) -> Result<NewsDetail, InfoSessionError> {
        adapter
            .fetch_news_detail(coordinator, article_id_or_link)
            .await
    }

    async fn fetch_info_news_catalog_once(
        adapter: &InfoSessionAdapter,
        coordinator: &SessionCoordinator,
    ) -> Result<
        (
            Vec<NewsSourceOption>,
            Result<Vec<NewsChannelOption>, InfoSessionError>,
        ),
        InfoSessionError,
    > {
        // Both requests share the same proven INFO session and cookie jar.
        // Keep the CSRF bootstrap serial so one request cannot race a cookie
        // refresh performed by the other.
        let sources = adapter.fetch_news_sources(coordinator).await?;
        let channels = adapter.fetch_news_channels(coordinator).await;
        Ok((sources, channels))
    }

    pub async fn load_info_news_catalog(&mut self) -> Result<InfoNewsCatalogDto, String> {
        crate::telemetry::observe("info", "load_info_news_catalog", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_info_reader_session(&user).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return self.fail("INFO 服务会话未建立");
            };
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
                || !Arc::ptr_eq(
                    adapter.transport().cookie_jar(),
                    self.identity.transport().cookie_jar(),
                )
            {
                return self.fail("INFO 新闻目录账号会话未确认");
            }
            let mut result = Self::fetch_info_news_catalog_once(adapter, &self.coordinator).await;
            if matches!(&result, Err(InfoSessionError::LoginRequired))
                || matches!(&result, Ok((_, Err(InfoSessionError::LoginRequired))))
            {
                self.invalidate_service_session(ServiceId::Info);
                self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                    .map_err(|_| self.record_error("INFO 新闻目录会话续接未完成".to_owned()))?;
                let Some(adapter) = self.info_adapter.as_ref() else {
                    return self.fail("INFO 新闻目录续接后会话未建立");
                };
                result = Self::fetch_info_news_catalog_once(adapter, &self.coordinator).await;
                if matches!(&result, Err(InfoSessionError::LoginRequired))
                    || matches!(&result, Ok((_, Err(InfoSessionError::LoginRequired))))
                {
                    self.invalidate_service_session(ServiceId::Info);
                    return self.fail("INFO 新闻目录会话仍已过期，请重新登录");
                }
            }
            let (sources, channels) = result.map_err(|error| {
                self.record_business_failure("info", "info_news_catalog", info_failure_code(&error))
            })?;
            let (channels, status, channel_error) = match channels {
                Ok(channels) => (channels, "ready", None),
                Err(InfoSessionError::NewsHttpStatus { status })
                    if status == reqwest::StatusCode::NOT_FOUND =>
                {
                    // The pinned reference directory route is gone on the
                    // current server. Only IDs from a freshly verified news
                    // page may become partial filter options; this never
                    // claims to be the complete channel catalog.
                    let observed = self
                        .info_adapter
                        .as_ref()
                        .ok_or("INFO 服务会话未建立")?
                        .fetch_news_list(&self.coordinator, 1, 30, None, None)
                        .await;
                    let (observed, warning) = match observed {
                        Ok(page) => {
                            let channels = crate::info_news::channels_observed_on_news_page(&page);
                            let warning = if channels.is_empty() {
                                "INFO 栏目目录接口不存在；最新新闻中未发现可筛选栏目"
                            } else {
                                "INFO 栏目目录接口不存在；仅显示最新新闻中已发现的栏目"
                            };
                            (channels, warning)
                        }
                        Err(InfoSessionError::LoginRequired) => {
                            self.invalidate_service_session(ServiceId::Info);
                            return self.fail("INFO 新闻栏目候选读取时会话已过期，请重新建立");
                        }
                        Err(error) => {
                            let _ = self.record_business_failure(
                                "info",
                                "info_news_catalog_observed",
                                info_failure_code(&error),
                            );
                            (
                                Vec::new(),
                                "INFO 栏目目录接口不存在，最新新闻栏目候选读取失败；当前仅可按来源筛选",
                            )
                        }
                    };
                    (observed, "partial", Some(warning.to_owned()))
                }
                Err(error) => {
                    return Err(self.record_business_failure(
                        "info",
                        "info_news_catalog",
                        info_failure_code(&error),
                    ));
                }
            };
            self.allow_live_operation()?;
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
            {
                return self.fail("INFO 新闻目录账号会话未确认");
            }
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "info");
            Ok(InfoNewsCatalogDto {
                sources: sources
                    .into_iter()
                    .map(|option| InfoNewsFilterDto {
                        id: option.id,
                        label: option.name,
                    })
                    .collect(),
                channels: channels
                    .into_iter()
                    .map(|option| InfoNewsFilterDto {
                        id: option.id,
                        label: option.title,
                    })
                    .collect(),
                generated_at: Utc::now().to_rfc3339(),
                source: "live".to_owned(),
                status: status.to_owned(),
                channel_error,
            })
        })
        .await
    }

    /// Reads the user's INFO subscription rules without exposing server rule
    /// IDs or performing subscribe/unsubscribe operations.
    pub async fn load_info_news_subscriptions(
        &mut self,
    ) -> Result<InfoNewsSubscriptionsDto, String> {
        crate::telemetry::observe("info", "load_info_news_subscriptions", async {
            self.allow_live_operation()?;
            self.info_subscription_selectors.clear();
            self.info_subscription_owner = None;
            self.info_subscription_at = None;
            // A fresh read is the only thing that retires the "already sent
            // this condition" record: the list it returns is the service's
            // own answer about which rules now exist.
            self.info_news_dispatched_subscriptions.clear();
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_info_reader_session(&user).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return self.fail("INFO 服务会话未建立");
            };
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
                || !Arc::ptr_eq(
                    adapter.transport().cookie_jar(),
                    self.identity.transport().cookie_jar(),
                )
            {
                return self.fail("INFO 订阅账号会话未确认");
            }
            let mut result = adapter.fetch_news_subscriptions(&self.coordinator).await;
            if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                self.invalidate_service_session(ServiceId::Info);
                self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                    .map_err(|_| self.record_error("INFO 订阅会话续接未完成".to_owned()))?;
                let Some(adapter) = self.info_adapter.as_ref() else {
                    return self.fail("INFO 订阅续接后会话未建立");
                };
                if !self.service_session_is_proven(ServiceId::Info)
                    || self
                        .coordinator
                        .registry()
                        .snapshot_for(ServiceId::Info)
                        .user
                        .as_ref()
                        != Some(&user)
                    || !Arc::ptr_eq(
                        adapter.transport().cookie_jar(),
                        self.identity.transport().cookie_jar(),
                    )
                {
                    return self.fail("INFO 订阅续接后账号会话未确认");
                }
                result = adapter.fetch_news_subscriptions(&self.coordinator).await;
                if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                    self.invalidate_service_session(ServiceId::Info);
                    return self.fail("INFO 订阅会话仍已过期，请重新登录");
                }
            }
            let rules = result.map_err(|error| {
                self.record_business_failure(
                    "info",
                    "info_news_subscriptions",
                    info_failure_code(&error),
                )
            })?;
            self.allow_live_operation()?;
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
                || self.info_adapter.as_ref().is_none_or(|adapter| {
                    !Arc::ptr_eq(
                        adapter.transport().cookie_jar(),
                        self.identity.transport().cookie_jar(),
                    )
                })
            {
                return self.fail("INFO 订阅账号会话未确认");
            }
            let mut selectors = HashMap::new();
            let rules = rules
                .into_iter()
                .map(|rule| {
                    let selector = Uuid::new_v4().simple().to_string();
                    selectors.insert(selector.clone(), rule.id);
                    InfoNewsSubscriptionDto {
                        selector,
                        title: rule.title,
                        order: rule.order,
                        sources: rule.sources,
                        channels: rule.channels,
                        keyword: rule.keyword,
                    }
                })
                .collect();
            self.info_subscription_selectors = selectors;
            self.info_subscription_owner = Some(user.username.clone());
            self.info_subscription_at = Some(std::time::Instant::now());
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "info");
            Ok(InfoNewsSubscriptionsDto {
                rules,
                generated_at: Utc::now().to_rfc3339(),
                source: "live".to_owned(),
                status: "ready".to_owned(),
            })
        })
        .await
    }

    /// Reads one page for a rule selected from this runtime's recent live
    /// subscription list. Unknown, stale, or another account's selectors are
    /// rejected before the INFO request is built.
    pub async fn load_info_news_subscription_page(
        &mut self,
        selector: String,
        page: u32,
    ) -> Result<InfoNewsPageDto, String> {
        crate::telemetry::observe("info", "load_info_news_subscription_page", async {
            self.allow_live_operation()?;
            if !(1..=100).contains(&page) {
                return self.fail("INFO 订阅新闻页码无效");
            }
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_info_reader_session(&user).await?;
            let rule_id = selected_info_subscription_rule(
                self.info_subscription_owner.as_deref(),
                self.info_subscription_at,
                &self.info_subscription_selectors,
                &user.username,
                &selector,
            )
            .map(str::to_owned)
            .ok_or_else(|| self.record_error("INFO 订阅选择已失效，请刷新订阅规则".to_owned()))?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return self.fail("INFO 服务会话未建立");
            };
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
                || !Arc::ptr_eq(
                    adapter.transport().cookie_jar(),
                    self.identity.transport().cookie_jar(),
                )
            {
                return self.fail("INFO 订阅新闻账号会话未确认");
            }
            let page_result = adapter
                .fetch_news_by_subscription(&self.coordinator, page, &rule_id)
                .await;
            if matches!(&page_result, Err(InfoSessionError::LoginRequired)) {
                self.invalidate_service_session(ServiceId::Info);
                return self.fail("INFO 订阅新闻会话已过期，请重新读取订阅规则");
            }
            let page_result = page_result.map_err(|error| {
                self.record_business_failure(
                    "info",
                    "info_news_subscription_page",
                    info_failure_code(&error),
                )
            })?;
            self.allow_live_operation()?;
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
                || self.info_adapter.as_ref().is_none_or(|adapter| {
                    !Arc::ptr_eq(
                        adapter.transport().cookie_jar(),
                        self.identity.transport().cookie_jar(),
                    )
                })
                || self.info_subscription_owner.as_deref() != Some(&user.username)
                || self.info_subscription_selectors.get(&selector) != Some(&rule_id)
            {
                return self.fail("INFO 订阅新闻账号会话未确认");
            }
            self.remember_news_links(&page_result)?;
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "info");
            Ok(page_result.into())
        })
        .await
    }

    /// Reads all favorite pages under the current account-bound INFO session.
    /// The adapter rejects incomplete or changing pagination before any
    /// favorite item can be shown as a complete list.
    pub async fn load_info_news_favorites(&mut self) -> Result<InfoNewsFavoritesDto, String> {
        crate::telemetry::observe("info", "load_info_news_favorites", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_info_reader_session(&user).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return self.fail("INFO 服务会话未建立");
            };
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
                || !Arc::ptr_eq(
                    adapter.transport().cookie_jar(),
                    self.identity.transport().cookie_jar(),
                )
            {
                return self.fail("INFO 收藏账号会话未确认");
            }
            let mut result = adapter.fetch_all_favorite_news(&self.coordinator).await;
            if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                self.invalidate_service_session(ServiceId::Info);
                self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                    .map_err(|_| self.record_error("INFO 收藏会话续接未完成".to_owned()))?;
                let Some(adapter) = self.info_adapter.as_ref() else {
                    return self.fail("INFO 收藏续接后会话未建立");
                };
                if !self.service_session_is_proven(ServiceId::Info)
                    || self
                        .coordinator
                        .registry()
                        .snapshot_for(ServiceId::Info)
                        .user
                        .as_ref()
                        != Some(&user)
                    || !Arc::ptr_eq(
                        adapter.transport().cookie_jar(),
                        self.identity.transport().cookie_jar(),
                    )
                {
                    return self.fail("INFO 收藏续接后账号会话未确认");
                }
                result = adapter.fetch_all_favorite_news(&self.coordinator).await;
                if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                    self.invalidate_service_session(ServiceId::Info);
                    return self.fail("INFO 收藏会话仍已过期，请重新登录");
                }
            }
            let items = result.map_err(|error| {
                self.record_business_failure(
                    "info",
                    "info_news_favorites",
                    info_failure_code(&error),
                )
            })?;
            self.allow_live_operation()?;
            if !self.service_session_is_proven(ServiceId::Identity)
                || !self.service_session_is_proven(ServiceId::Info)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .user
                    .as_ref()
                    != Some(&user)
                || self.info_adapter.as_ref().is_none_or(|adapter| {
                    !Arc::ptr_eq(
                        adapter.transport().cookie_jar(),
                        self.identity.transport().cookie_jar(),
                    )
                })
            {
                return self.fail("INFO 收藏账号会话未确认");
            }
            self.remember_info_news_link_pairs(
                items
                    .iter()
                    .map(|item| (item.id.clone(), item.link.as_str().to_owned())),
                Some(user.username.clone()),
            )?;
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "info");
            Ok(InfoNewsFavoritesDto {
                empty: items.is_empty(),
                items: items.into_iter().map(Into::into).collect(),
                generated_at: Utc::now().to_rfc3339(),
                source: "live".to_owned(),
                status: "ready".to_owned(),
            })
        })
        .await
    }

    /// Adds one INFO article to the current account's favorites.
    ///
    /// The article is named only by a reference this runtime returned for the
    /// same proven account and link snapshot; a foreign, replaced or unknown
    /// reference is refused before any plan exists.  The write is dispatched
    /// exactly once and its result is never resolved by asking again: an
    /// unconfirmed outcome is reported as such and the caller must re-read the
    /// favorites list to learn what the account now holds.
    pub async fn add_info_news_favorite(
        &mut self,
        generation: u64,
        article_id: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("info", "add_info_news_favorite", async {
            news_write_runtime::add_favorite(self, generation, &article_id).await
        })
        .await
    }

    /// Removes one INFO article from the current account's favorites.
    pub async fn remove_info_news_favorite(
        &mut self,
        generation: u64,
        article_id: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("info", "remove_info_news_favorite", async {
            news_write_runtime::remove_favorite(self, generation, &article_id).await
        })
        .await
    }

    /// Adds one INFO subscription rule.
    ///
    /// The rule names a source or a channel of this account, or both, plus an
    /// optional keyword; a rule with neither is refused locally.  The same
    /// condition is not sent twice in one session without a fresh subscription
    /// read in between, because the service stores a second identical rule
    /// rather than deduplicating it.
    pub async fn add_info_news_subscription(
        &mut self,
        channel_id: Option<String>,
        source_id: Option<String>,
        keyword: Option<String>,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("info", "add_info_news_subscription", async {
            news_write_runtime::add_subscription(self, channel_id, source_id, keyword).await
        })
        .await
    }

    /// Removes one INFO subscription rule selected from this runtime's most
    /// recent rule read.
    pub async fn remove_info_news_subscription(
        &mut self,
        selector: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("info", "remove_info_news_subscription", async {
            news_write_runtime::remove_subscription(self, selector).await
        })
        .await
    }

    /// Reads the current account's own library reservation list.
    ///
    /// This is a read, so it may be repeated.  It is also the only operation
    /// that produces a cancellation selector: every row that still carries the
    /// service's own cancellation control is given a fresh opaque handle bound
    /// to this account and this read, and the service's identifier stays inside
    /// this Runtime.
    pub async fn load_library_reservations(&mut self) -> Result<LibraryReservationsDto, String> {
        crate::telemetry::observe("library", "load_library_reservations", async {
            library_write_runtime::load_reservations(self).await
        })
        .await
    }

    /// Books one seat of a section whose opening window this Runtime confirmed.
    ///
    /// The seat and its category both come from this Runtime's own inventory
    /// read for that same section and window, so a caller cannot name a seat the
    /// service never returned nor choose a seat category.  The booking is
    /// dispatched exactly once: an outcome the service did not confirm is
    /// reported as `library_write_unconfirmed` and is never sent again, so a
    /// caller must re-read the reservation list to learn what the account now
    /// holds.
    pub async fn book_library_seat(
        &mut self,
        section_id: u64,
        segment_id: u64,
        seat_id: u64,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("library", "book_library_seat", async {
            library_write_runtime::book_seat(self, section_id, segment_id, seat_id).await
        })
        .await
    }

    /// Applies one campus-card state change.
    ///
    /// The request has already been validated by its constructor.  The change is
    /// dispatched exactly once through the shared transport's exclusive gate,
    /// which returns the first response without following a redirect: a card
    /// mutation that may already have been applied is never sent twice.  A
    /// session error is **not** followed by an automatic re-authentication and a
    /// second send, for the same reason.
    ///
    /// The outcomes are reported distinctly through this Runtime's own recorded
    /// failure codes — confirmed (the code is cleared), declined
    /// (`card_write_refused`), unreadable (`card_write_unconfirmed`) and session
    /// gone (`card_write_session_expired`) — so the SDK layer can map a refusal
    /// and an unknown effect onto different public error codes.
    pub async fn apply_campus_card_write(
        &mut self,
        request: CampusCardWriteRequest,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("campus_card", "apply_campus_card_write", async {
            campus_card_write_runtime::apply_card_write(self, request).await
        })
        .await
    }

    /// Replaces the dormitory service account's own password.
    ///
    /// The route is the one the electricity reads already reach, so this uses the
    /// proven electricity session rather than establishing a second one.  The new
    /// password arrives as [`DormPassword`], is copied into exactly one body, and
    /// is never an argument of a log line, a DTO field or a recorded failure code.
    ///
    /// The reset is dispatched once through the exclusive gate and is never
    /// re-authenticated and re-sent: a password change whose answer was lost may
    /// already be in effect, so the caller is told the outcome is unconfirmed
    /// (`dorm_write_unconfirmed`) rather than having the change replayed.
    pub async fn apply_dorm_password_reset(
        &mut self,
        password: DormPassword,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("dorm_password", "apply_dorm_password_reset", async {
            dorm_password_write_runtime::apply_password_reset(self, password).await
        })
        .await
    }

    /// Cancels one reservation selected from this Runtime's latest reservation
    /// read.
    ///
    /// The caller names only a selector this Runtime minted for the same
    /// account; the service's own cancellation identifier never leaves this
    /// Runtime.  The cancellation is dispatched exactly once and an unconfirmed
    /// outcome is never replayed.
    pub async fn cancel_library_booking(
        &mut self,
        selector: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("library", "cancel_library_booking", async {
            library_write_runtime::cancel_booking(self, selector).await
        })
        .await
    }

    /// Turns on or off the power socket of one seat this Runtime's own seat read
    /// returned.
    ///
    /// This is the one library write that leaves the seat-inventory mapping: the
    /// socket service is hosted by the campus app origin and its request carries
    /// no booking token.  The seat's provenance rule is unchanged — the seat must
    /// be one this Runtime read for that section — and the write is dispatched
    /// exactly once, so an unconfirmed outcome is never replayed.
    pub async fn set_library_socket_state(
        &mut self,
        section_id: u64,
        seat_id: u64,
        is_available: bool,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("library", "set_library_socket_state", async {
            library_write_runtime::set_socket_state(self, section_id, seat_id, is_available).await
        })
        .await
    }

    /// Reads the venue's own image challenge for the booking form.
    ///
    /// The image is an ordinary read on the already-proved venue session, so it
    /// may be repeated: a person whose first image was unreadable asks for
    /// another.  The captcha a booking carries is always that person's
    /// transcription of one of these images — this Runtime never invents,
    /// guesses, re-reads or retries one.
    pub async fn load_sports_captcha(
        &mut self,
    ) -> Result<crate::sports_write::SportsCaptcha, String> {
        crate::telemetry::observe("sports", "load_sports_captcha", async {
            sports_write_runtime::load_sports_captcha(self).await
        })
        .await
    }

    /// Books one slot of a venue whose slot list this Runtime already read.
    ///
    /// The slot is named by the opaque selector [`Self::load_sports_resources_result`]
    /// minted for the same account, so the venue's own booking hash, the venue
    /// and item identifiers, the date and the cost all come from that same read
    /// and are never a caller's.  The contact number is the one the venue itself
    /// reported for this account, so a caller cannot make the venue contact a
    /// third party.
    ///
    /// The order is dispatched exactly once through the exclusive gate and is
    /// never re-authenticated and re-sent: an order whose answer was lost may
    /// already be in effect, so the caller is told the outcome is unconfirmed
    /// (`sports_write_unconfirmed`) rather than having it replayed.  A refusal
    /// the venue itself worded (`sports_write_refused`) is a definite "nothing
    /// was booked".
    pub async fn book_sports_slot(
        &mut self,
        selector: String,
        captcha: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("sports", "book_sports_slot", async {
            sports_write_runtime::book_slot(self, selector, captcha).await
        })
        .await
    }

    /// Withdraws one reservation selected from this Runtime's latest reservation
    /// read.
    ///
    /// The caller names only a selector this Runtime minted for the same
    /// account; the venue's own booking identifier never leaves this Runtime.
    /// The withdrawal is dispatched exactly once, and an unconfirmed outcome is
    /// never replayed.
    pub async fn cancel_sports_reservation(
        &mut self,
        selector: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("sports", "cancel_sports_reservation", async {
            sports_write_runtime::cancel_reservation(self, selector).await
        })
        .await
    }

    pub async fn load_info_news(
        &mut self,
        page: u32,
        page_size: u32,
        source_id: Option<String>,
        channel_id: Option<String>,
    ) -> Result<InfoNewsPageDto, String> {
        self.load_info_news_with_policy_api(
            page,
            page_size,
            source_id,
            channel_id,
            RuntimeReadPolicy::PreferFreshCache,
        )
        .await
    }

    pub async fn load_info_news_with_policy_api(
        &mut self,
        page: u32,
        page_size: u32,
        source_id: Option<String>,
        channel_id: Option<String>,
        policy: RuntimeReadPolicy,
    ) -> Result<InfoNewsPageDto, String> {
        self.load_info_news_with_policy(page, page_size, source_id, channel_id, policy.into())
            .await
    }

    pub(crate) async fn load_info_news_with_policy(
        &mut self,
        page: u32,
        page_size: u32,
        source_id: Option<String>,
        channel_id: Option<String>,
        policy: ReadPolicy,
    ) -> Result<InfoNewsPageDto, String> {
        crate::telemetry::observe("info", "load_info_news", async {
            if policy != ReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == ReadPolicy::CacheOnly => {
                    return Err(self.record_business_failure(
                        "info",
                        "info_news_list",
                        "info_news_cache_miss",
                    ));
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };

            let mut cache = JsonFileCache::<InfoNewsPageCachePayload>::new(
                info_news_cache_path(
                    &self.cache_path,
                    &user.username,
                    "list",
                    page,
                    page_size,
                    source_id.as_deref(),
                    channel_id.as_deref(),
                    "",
                    None,
                    false,
                ),
                INFO_NEWS_CACHE_SCHEMA_VERSION,
                INFO_NEWS_CACHE_SERVICE,
            );
            let mut stale_cache = None;
            match cache.read() {
                Ok(Some(envelope))
                    if info_news_cache_payload_is_valid(
                        &envelope.payload,
                        &user.username,
                        "list",
                        page,
                        page_size,
                        source_id.as_deref(),
                        channel_id.as_deref(),
                        "",
                        None,
                        false,
                    ) && info_news_cache_is_usable(&envelope.payload.generated_at)
                        && info_news_page_cache_is_still_current(
                            self,
                            &user.username,
                            &envelope.payload.generated_at,
                        ) =>
                {
                    let payload = envelope.payload;
                    let fresh = info_news_cache_is_fresh(&payload.generated_at);
                    if policy == ReadPolicy::CacheOnly
                        || (fresh
                            && policy != ReadPolicy::RefreshOrCached
                            && policy != ReadPolicy::Refresh)
                    {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != ReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
                Ok(Some(_)) | Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "info_news_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                }
            }

            if policy == ReadPolicy::CacheOnly {
                return Err(self.record_business_failure(
                    "info",
                    "info_news_list",
                    "info_news_cache_miss",
                ));
            }

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
                cache = JsonFileCache::<InfoNewsPageCachePayload>::new(
                    info_news_cache_path(
                        &self.cache_path,
                        &user.username,
                        "list",
                        page,
                        page_size,
                        source_id.as_deref(),
                        channel_id.as_deref(),
                        "",
                        None,
                        false,
                    ),
                    INFO_NEWS_CACHE_SCHEMA_VERSION,
                    INFO_NEWS_CACHE_SERVICE,
                );
            }

            // A stale feed gets one normal live attempt while Identity is
            // proven. The reader owns the lazy portal + INFO handoff so a
            // cache miss after an app restart does not require a separate
            // manual service-page action. Only an explicit stale-session
            // response from an already established INFO adapter enters the
            // bounded automatic-refresh path below.
            if !self.service_session_is_proven(ServiceId::Info) {
                if let Err(error) = self.ensure_info_reader_session(&user).await {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
            }
            let Some(adapter) = self.info_adapter.as_ref() else {
                return self.fail("INFO 服务会话未建立");
            };
            let mut result = Self::fetch_info_news_list_once(
                adapter,
                &self.coordinator,
                page,
                page_size,
                source_id.as_deref(),
                channel_id.as_deref(),
            )
            .await;
            if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                self.invalidate_service_session(ServiceId::Info);
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 会话续接失败，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(self.record_error(format!("INFO 新闻列表自动续接失败: {error}")));
                }
                let Some(adapter) = self.info_adapter.as_ref() else {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 会话续接后仍不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("INFO 新闻列表自动续接后会话未建立");
                };
                result = Self::fetch_info_news_list_once(
                    adapter,
                    &self.coordinator,
                    page,
                    page_size,
                    source_id.as_deref(),
                    channel_id.as_deref(),
                )
                .await;
                if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                    self.invalidate_service_session(ServiceId::Info);
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 新闻会话仍已过期，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("INFO 新闻列表自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(news_page) => {
                    self.remember_news_links(&news_page)?;
                    let generated_at = Utc::now();
                    let mut mapped: InfoNewsPageDto = news_page.into();
                    mapped.generated_at = Some(generated_at.to_rfc3339());
                    mapped.source = Some("live".to_owned());
                    mapped.status = Some("ready".to_owned());
                    mapped.error = None;
                    let payload = InfoNewsPageCachePayload {
                        account_scope: cache_account_scope(&user.username),
                        feed: "list".to_owned(),
                        page,
                        page_size,
                        source_id,
                        channel_id,
                        keyword: String::new(),
                        channel_filter_label: None,
                        exact_match: false,
                        generated_at,
                        items: mapped.items.clone(),
                    };
                    if info_news_cache_payload_is_valid(
                        &payload,
                        &user.username,
                        "list",
                        page,
                        page_size,
                        payload.source_id.as_deref(),
                        payload.channel_id.as_deref(),
                        "",
                        None,
                        false,
                    ) {
                        if let Err(error) = cache.write(&payload) {
                            tracing::warn!(
                                target: "thukit::storage",
                                event = "info_news_cache_write_failed",
                                reason = "storage_io",
                                error = %error
                            );
                        }
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "info");
                    Ok(mapped)
                }
                Err(error) => {
                    self.last_info_failure_code = Some(info_failure_code(&error));
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    if matches!(
                        error,
                        InfoSessionError::IdentityNotAuthenticated
                            | InfoSessionError::IdentityUserMissing
                            | InfoSessionError::IdentityUserMismatch
                    ) {
                        self.invalidate_service_session(ServiceId::Info);
                    }
                    Err(self.record_error(format!("INFO 新闻列表: {error}")))
                }
            }
        })
        .await
    }

    /// Searches the INFO portal's real news endpoint using its observed
    /// `esParamClass` payload.  `channel_filter_label` is the localized label
    /// expected by the server, not a client-side channel guess.
    pub async fn search_info_news(
        &mut self,
        page: u32,
        keyword: String,
        channel_filter_label: Option<String>,
        exact_match: bool,
    ) -> Result<InfoNewsPageDto, String> {
        self.search_info_news_with_policy(
            page,
            keyword,
            channel_filter_label,
            exact_match,
            ReadPolicy::PreferFreshCache,
        )
        .await
    }

    pub(crate) async fn search_info_news_with_policy(
        &mut self,
        page: u32,
        keyword: String,
        channel_filter_label: Option<String>,
        exact_match: bool,
        policy: ReadPolicy,
    ) -> Result<InfoNewsPageDto, String> {
        crate::telemetry::observe("info", "search_info_news", async {
            if policy != ReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            // Search follows the same cache-first boundary as the ordinary
            // INFO list reader.  An expired Identity snapshot or matching
            // resume metadata is enough to identify an account-bound cache;
            // it is deliberately not enough to authorize the live search
            // request below.
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == ReadPolicy::CacheOnly => {
                    return Err(self.record_business_failure(
                        "info",
                        "info_news_search",
                        "info_news_cache_miss",
                    ));
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            let mut cache = JsonFileCache::<InfoNewsPageCachePayload>::new(
                info_news_cache_path(
                    &self.cache_path,
                    &user.username,
                    "search",
                    page,
                    0,
                    None,
                    None,
                    &keyword,
                    channel_filter_label.as_deref(),
                    exact_match,
                ),
                INFO_NEWS_CACHE_SCHEMA_VERSION,
                INFO_NEWS_CACHE_SERVICE,
            );
            let mut stale_cache = None;
            match cache.read() {
                Ok(Some(envelope))
                    if info_news_cache_payload_is_valid(
                        &envelope.payload,
                        &user.username,
                        "search",
                        page,
                        0,
                        None,
                        None,
                        &keyword,
                        channel_filter_label.as_deref(),
                        exact_match,
                    ) && info_news_cache_is_usable(&envelope.payload.generated_at)
                        && info_news_page_cache_is_still_current(
                            self,
                            &user.username,
                            &envelope.payload.generated_at,
                        ) =>
                {
                    let payload = envelope.payload;
                    let fresh = info_news_cache_is_fresh(&payload.generated_at);
                    if policy == ReadPolicy::CacheOnly
                        || (fresh
                            && policy != ReadPolicy::RefreshOrCached
                            && policy != ReadPolicy::Refresh)
                    {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != ReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
                Ok(Some(_)) | Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "info_news_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                }
            }

            if policy == ReadPolicy::CacheOnly {
                return Err(self.record_business_failure(
                    "info",
                    "info_news_search",
                    "info_news_cache_miss",
                ));
            }

            // A cache miss is the only point at which this operation may
            // cross the live Identity boundary.  Refreshing can replace an
            // expired account context, so rebuild the write path using the
            // user actually returned by the verified live boundary.
            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告搜索暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告搜索暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
                cache = JsonFileCache::<InfoNewsPageCachePayload>::new(
                    info_news_cache_path(
                        &self.cache_path,
                        &user.username,
                        "search",
                        page,
                        0,
                        None,
                        None,
                        &keyword,
                        channel_filter_label.as_deref(),
                        exact_match,
                    ),
                    INFO_NEWS_CACHE_SCHEMA_VERSION,
                    INFO_NEWS_CACHE_SERVICE,
                );
            }

            if !self.service_session_is_proven(ServiceId::Info) {
                if let Err(error) = self.ensure_info_reader_session(&user).await {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告搜索暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
            }
            let Some(adapter) = self.info_adapter.as_ref() else {
                return self.fail("INFO 服务会话未建立");
            };
            let mut input =
                NewsSearchInput::new(keyword.clone(), page).with_exact_match(exact_match);
            if let Some(label) = channel_filter_label.clone() {
                input = input.with_channel_filter(label);
            }
            let mut result = Self::search_info_news_once(adapter, &self.coordinator, &input).await;
            if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                self.invalidate_service_session(ServiceId::Info);
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 会话续接失败，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(self.record_error(format!("INFO 新闻搜索自动续接失败: {error}")));
                }
                let Some(adapter) = self.info_adapter.as_ref() else {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 会话续接后仍不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("INFO 新闻搜索自动续接后会话未建立");
                };
                result = Self::search_info_news_once(adapter, &self.coordinator, &input).await;
                if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                    self.invalidate_service_session(ServiceId::Info);
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 新闻会话仍已过期，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("INFO 新闻搜索自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(news_page) => {
                    self.remember_news_links(&news_page)?;
                    let generated_at = Utc::now();
                    let mut mapped: InfoNewsPageDto = news_page.into();
                    mapped.generated_at = Some(generated_at.to_rfc3339());
                    mapped.source = Some("live".to_owned());
                    mapped.status = Some("ready".to_owned());
                    mapped.error = None;
                    let payload = InfoNewsPageCachePayload {
                        account_scope: cache_account_scope(&user.username),
                        feed: "search".to_owned(),
                        page,
                        page_size: 0,
                        source_id: None,
                        channel_id: None,
                        keyword,
                        channel_filter_label,
                        exact_match,
                        generated_at,
                        items: mapped.items.clone(),
                    };
                    if info_news_cache_payload_is_valid(
                        &payload,
                        &user.username,
                        "search",
                        page,
                        0,
                        None,
                        None,
                        &payload.keyword,
                        payload.channel_filter_label.as_deref(),
                        exact_match,
                    ) {
                        if let Err(error) = cache.write(&payload) {
                            tracing::warn!(
                                target: "thukit::storage",
                                event = "info_news_cache_write_failed",
                                reason = "storage_io",
                                error = %error
                            );
                        }
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "info");
                    Ok(mapped)
                }
                Err(error) => {
                    self.last_info_failure_code = Some(info_failure_code(&error));
                    if let Some(payload) = stale_cache.take() {
                        self.remember_cached_news_links(&payload, &user.username)?;
                        self.last_error = None;
                        return Ok(map_info_news_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时公告搜索暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    if matches!(
                        error,
                        InfoSessionError::IdentityNotAuthenticated
                            | InfoSessionError::IdentityUserMissing
                            | InfoSessionError::IdentityUserMismatch
                    ) {
                        self.invalidate_service_session(ServiceId::Info);
                    }
                    Err(self.record_error(format!("INFO 新闻搜索: {error}")))
                }
            }
        })
        .await
    }

    /// Keeps the legacy detail shape for deterministic callers that predate
    /// source-aware INFO payloads. Production Flutter uses the result method
    /// below so cache provenance is not discarded at the Rust boundary.
    pub async fn load_info_news_detail(
        &mut self,
        article_id: String,
    ) -> Result<InfoNewsDetailDto, String> {
        self.load_info_news_detail_result(article_id)
            .await
            .map(|result| InfoNewsDetailDto {
                id: result.id,
                title: result.title,
                content_html: result.content_html,
                summary: result.summary,
                attachments: result.attachments,
            })
    }

    /// Loads one INFO article with an account- and link-bound provenance
    /// envelope. A fresh detail cache is returned before any INFO handoff. A
    /// bounded stale cache is used only after a live handoff/read fails; it is
    /// never presented as a live article and it never establishes INFO proof.
    pub async fn load_info_news_detail_result(
        &mut self,
        article_id: String,
    ) -> Result<InfoNewsDetailResultDto, String> {
        self.load_info_news_detail_result_with_policy(article_id, ReadPolicy::PreferFreshCache)
            .await
    }

    pub(crate) async fn load_info_news_detail_result_with_policy(
        &mut self,
        article_id: String,
        policy: ReadPolicy,
    ) -> Result<InfoNewsDetailResultDto, String> {
        crate::telemetry::observe("info", "load_info_news_detail_result", async {
            if policy != ReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let article_id = article_id.trim().to_owned();
            if article_id.is_empty() {
                return self.fail("INFO 新闻编号无效");
            }

            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == ReadPolicy::CacheOnly => {
                    return Err(self.record_business_failure(
                        "info",
                        "info_news_detail",
                        "info_news_cache_miss",
                    ));
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };

            // A detail cache is eligible only when this exact article id is
            // bound to a server-returned link for the current account. The
            // mapping normally lives in memory after a list read; after an app
            // restart, the Rust-owned bounded scanner below recovers the same
            // link from a payload that proves all three values. Directly
            // supplied ids remain live-readable for compatibility, but cannot
            // create a durable cache without a proven link.
            let mut bound_link = (self.info_news_link_owner.as_deref()
                == Some(user.username.as_str()))
            .then(|| self.info_news_links.get(&article_id).cloned())
            .flatten();
            // A recovered link is remembered as recovered, not as a list
            // read: it proves this one (account, article, link) triple and
            // must not repopulate the account's list mapping.
            let mut bound_link_is_recovered = false;
            let mut stale_cache = None;
            if let Some(bound_link_value) = bound_link.as_deref() {
                let cache = JsonFileCache::<InfoNewsDetailCachePayload>::new(
                    info_news_detail_cache_path(
                        &self.cache_path,
                        &user.username,
                        &article_id,
                        bound_link_value,
                    ),
                    INFO_NEWS_DETAIL_CACHE_SCHEMA_VERSION,
                    INFO_NEWS_DETAIL_CACHE_SERVICE,
                );
                match cache.read() {
                    Ok(Some(envelope))
                        if info_news_detail_cache_payload_is_valid(
                            &envelope.payload,
                            &user.username,
                            &article_id,
                            bound_link_value,
                        ) && info_news_detail_cache_is_usable(
                            &envelope.payload.generated_at,
                        ) =>
                    {
                        let payload = envelope.payload;
                        let fresh = info_news_detail_cache_is_fresh(&payload.generated_at);
                        if fresh
                            && policy != ReadPolicy::RefreshOrCached
                            && policy != ReadPolicy::Refresh
                        {
                            self.last_error = None;
                            return Ok(map_info_news_detail_cache_payload(
                                &payload, "cache", "ready", None,
                            ));
                        }
                        if policy != ReadPolicy::Refresh {
                            stale_cache = Some(payload);
                        }
                    }
                    Ok(Some(_)) | Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(
                            target: "thukit::storage",
                            event = "info_news_detail_cache_read_failed",
                            reason = "cache_unavailable",
                            error = %error
                        );
                    }
                }
            }

            // The first process may have written a detail without the second
            // process having loaded the list. Recover only a matching typed
            // envelope; never turn an arbitrary article id into a path or URL.
            if stale_cache.is_none() {
                if let Some((payload, _path)) =
                    find_info_news_detail_cache(&self.cache_path, &user.username, &article_id)
                {
                    bound_link = Some(payload.bound_link.clone());
                    bound_link_is_recovered = true;
                    let fresh = info_news_detail_cache_is_fresh(&payload.generated_at);
                    if policy == ReadPolicy::CacheOnly
                        || (fresh
                            && policy != ReadPolicy::RefreshOrCached
                            && policy != ReadPolicy::Refresh)
                    {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != ReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
            }
            let detail_cache = bound_link.as_deref().map(|link| {
                JsonFileCache::<InfoNewsDetailCachePayload>::new(
                    info_news_detail_cache_path(
                        &self.cache_path,
                        &user.username,
                        &article_id,
                        link,
                    ),
                    INFO_NEWS_DETAIL_CACHE_SCHEMA_VERSION,
                    INFO_NEWS_DETAIL_CACHE_SERVICE,
                )
            });

            if policy == ReadPolicy::CacheOnly {
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_info_news_detail_cache_payload(
                        &payload, "cache", "stale", None,
                    ));
                }
                return Err(self.record_business_failure(
                    "info",
                    "info_news_detail",
                    "info_news_cache_miss",
                ));
            }

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时新闻详情暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时新闻详情暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
            }

            // A stale detail should still make one normal live attempt when
            // identity is proven. This also lets an app restart rebuild INFO
            // lazily; if the handoff is unavailable, the bounded cache below
            // remains useful without pretending that INFO is authenticated.
            if !self.service_session_is_proven(ServiceId::Info) {
                if let Err(error) = self.ensure_info_reader_session(&user).await {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时新闻详情暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
            }
            // A binding read may adopt a link only from this account's own
            // state. An in-memory mapping must match it exactly; a link
            // recovered from the typed cache payload already proves the same
            // three values inside the bounded scanner, so it must not be
            // rejected for being absent from a map that a restart erased --
            // but it still never licenses a foreign owner.
            let binding_is_authorized = if bound_link_is_recovered {
                self.info_news_link_owner
                    .as_deref()
                    .is_none_or(|owner| owner == user.username.as_str())
            } else {
                self.info_news_link_owner.as_deref() == Some(user.username.as_str())
                    && self.info_news_links.get(&article_id).map(String::as_str)
                        == bound_link.as_deref()
            };
            if bound_link.is_some() && !binding_is_authorized {
                self.invalidate_info_news_links();
                return Err(self.record_business_failure(
                    "info",
                    "info_detail",
                    "info_news_account_changed",
                ));
            }
            let Some(adapter) = self.info_adapter.as_ref() else {
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_info_news_detail_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("INFO 服务会话未建立，当前显示已验证缓存".to_owned()),
                    ));
                }
                return self.fail("INFO 服务会话未建立");
            };
            let link = bound_link.clone().unwrap_or_else(|| article_id.clone());
            let replay_fence = self.identity.transport().replay_fence();
            let mut result =
                Self::fetch_info_news_detail_once(adapter, &self.coordinator, &link).await;
            if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                self.invalidate_service_session(ServiceId::Info);
                // A typed login response can authorize session reconciliation,
                // but never reusing a ticketed article navigation that has
                // already crossed the consuming-dispatch boundary.
                if !replay_fence.permits_probe_retry(self.identity.transport()) {
                    if let Some(payload) = stale_cache.take() {
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("新闻链接需要重新验证，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(self.record_business_failure(
                        "info",
                        "info_detail",
                        "info_news_reauth_needs_user",
                    ));
                }
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 新闻详情自动续接失败，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(self.record_error(format!("INFO 新闻详情自动续接失败: {error}")));
                }
                let Some(adapter) = self.info_adapter.as_ref() else {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some(
                                "INFO 新闻详情自动续接后会话未建立，当前显示已验证缓存".to_owned(),
                            ),
                        ));
                    }
                    return self.fail("INFO 新闻详情自动续接后会话未建立");
                };
                result = Self::fetch_info_news_detail_once(adapter, &self.coordinator, &link).await;
                if matches!(&result, Err(InfoSessionError::LoginRequired)) {
                    self.invalidate_service_session(ServiceId::Info);
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("INFO 新闻详情自动续接后仍已过期，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("INFO 新闻详情自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(mut detail) => {
                    if detail.id.is_empty() {
                        detail.id = article_id.clone();
                    }
                    let generated_at = Utc::now();
                    let mapped = InfoNewsDetailResultDto {
                        // The adapter validates the concrete upstream xxid /
                        // publication id. The facade identity is the requested
                        // list item (or exact link), matching its cache key and
                        // Flutter's requestedArticleId contract.
                        id: article_id.clone(),
                        title: detail.title.clone(),
                        content_html: detail.content_html.clone(),
                        summary: detail.summary.clone(),
                        attachments: detail
                            .attachments
                            .iter()
                            .map(|attachment| InfoNewsAttachmentDto {
                                id: attachment.id.clone(),
                                name: attachment.name.clone(),
                            })
                            .collect(),
                        generated_at: generated_at.to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    };
                    if let (Some(cache), Some(bound_link)) =
                        (detail_cache.as_ref(), bound_link.as_deref())
                    {
                        let payload = InfoNewsDetailCachePayload {
                            account_scope: cache_account_scope(&user.username),
                            article_id: article_id.clone(),
                            bound_link: bound_link.to_owned(),
                            generated_at,
                            title: detail.title,
                            content_html: detail.content_html,
                            summary: detail.summary,
                            attachments: mapped.attachments.clone(),
                        };
                        if info_news_detail_cache_payload_is_valid(
                            &payload,
                            &user.username,
                            &article_id,
                            bound_link,
                        ) {
                            if let Err(error) = cache.write(&payload) {
                                tracing::warn!(
                                    target: "thukit::storage",
                                    event = "info_news_detail_cache_write_failed",
                                    reason = "storage_io",
                                    error = %error
                                );
                            }
                        }
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "info");
                    Ok(mapped)
                }
                Err(error) => {
                    self.last_info_failure_code = Some(info_failure_code(&error));
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_info_news_detail_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时新闻详情暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    if matches!(
                        error,
                        InfoSessionError::IdentityNotAuthenticated
                            | InfoSessionError::IdentityUserMissing
                            | InfoSessionError::IdentityUserMismatch
                    ) {
                        self.invalidate_service_session(ServiceId::Info);
                    }
                    Err(self.record_business_failure(
                        "info",
                        "info_detail",
                        info_failure_code(&error),
                    ))
                }
            }
        })
        .await
    }

    /// Legacy area-tree shape retained for small deterministic gateways.
    pub async fn load_library_area_tree(
        &mut self,
    ) -> Result<crate::library_read::LibraryAreaTreeDto, String> {
        self.load_library_area_tree_result().await.map(|result| {
            crate::library_read::LibraryAreaTreeDto {
                areas: result.areas,
            }
        })
    }

    /// Reads the library area directory with an account-bound cache. The
    /// cache contains only the directory; seat inventory and socket state
    /// continue to require a live request.
    pub async fn load_library_area_tree_result(
        &mut self,
    ) -> Result<LibraryAreaTreeResultDto, String> {
        self.load_library_area_tree_result_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_library_area_tree_result_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<LibraryAreaTreeResultDto, String> {
        crate::telemetry::observe("library", "load_library_area_tree_result", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            let cache = JsonFileCache::<LibraryAreaTreeCachePayload>::new(
                library_area_cache_path(&self.cache_path, &user.username),
                LIBRARY_AREA_CACHE_SCHEMA_VERSION,
                LIBRARY_AREA_CACHE_SERVICE,
            );
            let mut stale_cache = None;
            match cache.read() {
                Ok(Some(envelope))
                    if library_area_tree_cache_payload_is_valid(
                        &envelope.payload,
                        &user.username,
                    ) && library_area_cache_is_usable(&envelope.payload.generated_at) =>
                {
                    let payload = envelope.payload;
                    let fresh = library_area_cache_is_fresh(&payload.generated_at);
                    if policy == RuntimeReadPolicy::CacheOnly
                        || (fresh && policy != RuntimeReadPolicy::Refresh)
                    {
                        self.remember_library_section_ids(&payload.areas);
                        self.last_error = None;
                        return Ok(map_library_area_cache_payload(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != RuntimeReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
                Ok(Some(_)) | Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "library_area_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_library_section_ids(&payload.areas);
                        self.last_error = None;
                        return Ok(map_library_area_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆区域暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_library_section_ids(&payload.areas);
                        self.last_error = None;
                        return Ok(map_library_area_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆区域暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
            }

            if !self.service_session_is_proven(ServiceId::Library) {
                if let Err(error) = self.ensure_info_and_library(&user).await {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_library_section_ids(&payload.areas);
                        self.last_error = None;
                        return Ok(map_library_area_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆区域暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
            }
            let Some(adapter) = self.library_adapter.as_ref() else {
                if let Some(payload) = stale_cache.take() {
                    self.remember_library_section_ids(&payload.areas);
                    self.last_error = None;
                    return Ok(map_library_area_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("图书馆服务会话未建立，当前显示已验证缓存".to_owned()),
                    ));
                }
                return self.fail("图书馆服务会话未建立");
            };
            let mut result = if let Some(tree) = self.library_area_tree_prefetch.take() {
                Ok(tree)
            } else {
                adapter.read_area_tree().await
            };
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_service_session(ServiceId::Library);
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Library)
                    .await
                {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_library_section_ids(&payload.areas);
                        self.last_error = None;
                        return Ok(map_library_area_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("图书馆区域自动续接失败，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(self.record_error(format!("图书馆区域自动续接失败: {error}")));
                }
                result = if let Some(tree) = self.library_area_tree_prefetch.take() {
                    Ok(tree)
                } else {
                    let Some(adapter) = self.library_adapter.as_ref() else {
                        if let Some(payload) = stale_cache.take() {
                            self.remember_library_section_ids(&payload.areas);
                            self.last_error = None;
                            return Ok(map_library_area_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some(
                                    "图书馆区域自动续接后会话未建立，当前显示已验证缓存".to_owned(),
                                ),
                            ));
                        }
                        return self.fail("图书馆区域自动续接后会话未建立");
                    };
                    adapter.read_area_tree().await
                };
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_service_session(ServiceId::Library);
                    if let Some(payload) = stale_cache.take() {
                        self.remember_library_section_ids(&payload.areas);
                        self.last_error = None;
                        return Ok(map_library_area_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("图书馆区域自动续接后仍已过期，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("图书馆区域自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(tree) => {
                    self.remember_library_section_ids(&tree.areas);
                    let generated_at = Utc::now();
                    let payload = LibraryAreaTreeCachePayload {
                        account_scope: cache_account_scope(&user.username),
                        generated_at,
                        areas: tree.areas.clone(),
                    };
                    if library_area_tree_cache_payload_is_valid(&payload, &user.username) {
                        if let Err(error) = cache.write(&payload) {
                            tracing::warn!(
                                target: "thukit::storage",
                                event = "library_area_cache_write_failed",
                                reason = "storage_io",
                                error = %error
                            );
                        }
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "library");
                    Ok(map_library_area_cache_payload(
                        &payload, "live", "ready", None,
                    ))
                }
                Err(error) => {
                    if let Some(payload) = stale_cache.take() {
                        self.remember_library_section_ids(&payload.areas);
                        self.last_error = None;
                        return Ok(map_library_area_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆区域暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    Err(self.record_business_failure(
                        "library",
                        "library_read",
                        error.diagnostic_code(),
                    ))
                }
            }
        })
        .await
    }

    /// Reads floors only for a library id confirmed by this Runtime's root
    /// directory. A root id is never passed to the day-segment endpoint.
    pub async fn load_library_floors(
        &mut self,
        library_id: u64,
    ) -> Result<crate::library_read::LibraryAreaTreeDto, String> {
        crate::telemetry::observe("library", "load_library_floors", async {
            self.allow_live_operation()?;
            if library_id == 0 || !self.library_root_ids.contains(&library_id) {
                return self.fail("图书馆编号未在已验证目录中");
            }
            self.library_seat_hierarchy_active = true;
            let user = self.ensure_identity_user_for_live_read().await?;
            if !self.service_session_is_proven(ServiceId::Library) {
                self.ensure_info_and_library(&user).await?;
            }
            // Recheck after a handoff: a cache-backed directory must not
            // authorize an id that the current server directory removed.
            if !self.library_root_ids.contains(&library_id) {
                return self.fail("图书馆编号不在当前服务目录中");
            }
            let adapter = self
                .library_adapter
                .as_ref()
                .ok_or("图书馆服务会话未建立")?;
            let result = adapter.read_area_children(library_id).await;
            let floors = self.accept_library_discovery(result)?;
            self.library_floor_ids = floors
                .areas
                .iter()
                .filter(|area| area.id > 0 && area.is_valid != Some(false))
                .map(|area| area.id)
                .collect();
            self.library_seat_section_ids.clear();
            self.library_confirmed_seat_windows.clear();
            self.library_confirmed_seats.clear();
            self.extend_library_section_ids(&floors.areas);
            self.library_area_tree_prefetch = None;
            self.last_error = None;
            self.persist_identity_resume_state_after_live_read("library");
            Ok(floors)
        })
        .await
    }

    /// Reads selectable seat sections beneath a confirmed floor. The date
    /// choice is bounded to today or tomorrow, matching the reference flow.
    pub async fn load_library_sections_for_day(
        &mut self,
        floor_id: u64,
        day_offset: u8,
    ) -> Result<crate::library_read::LibraryAreaTreeDto, String> {
        if day_offset > 1 {
            return self.fail("图书馆日期选择无效");
        }
        let day = campus_date_at(Utc::now())
            .checked_add_days(chrono::Days::new(u64::from(day_offset)))
            .ok_or("图书馆日期选择无效")?
            .format("%Y-%m-%d")
            .to_string();
        self.load_library_sections_for_campus_date(floor_id, day)
            .await
    }

    /// Reads sections for one exact, currently supported campus date. Keeping
    /// the validated date fixed across authentication handoff avoids turning a
    /// `Today` selection into a different request if midnight passes in flight.
    pub(crate) async fn load_library_sections_for_campus_date(
        &mut self,
        floor_id: u64,
        requested_day: String,
    ) -> Result<crate::library_read::LibraryAreaTreeDto, String> {
        crate::telemetry::observe("library", "load_library_sections_for_day", async {
            self.allow_live_operation()?;
            let parsed_day = NaiveDate::parse_from_str(&requested_day, "%Y-%m-%d")
                .map_err(|_| String::from("图书馆日期选择无效"))?;
            if parsed_day.format("%Y-%m-%d").to_string() != requested_day {
                return self.fail("图书馆日期选择无效");
            }
            if !library_campus_date_is_current_or_tomorrow(parsed_day, Utc::now()) {
                return self.fail("图书馆日期选择已过期，请重新选择");
            }
            if floor_id == 0 || !self.library_floor_ids.contains(&floor_id) {
                return self.fail("图书馆楼层编号未在已验证目录中");
            }
            self.ensure_library_reader_session().await?;
            if !library_campus_date_is_current_or_tomorrow(parsed_day, Utc::now()) {
                return self.fail("图书馆日期选择已过期，请重新选择");
            }
            if !self.library_floor_ids.contains(&floor_id) {
                return self.fail("图书馆楼层目录已更新，请重新选择");
            }
            let day = requested_day;
            let adapter = self
                .library_adapter
                .as_ref()
                .ok_or("图书馆服务会话未建立")?;
            let result = adapter.read_area_for_day(floor_id, &day).await;
            if !library_campus_date_is_current_or_tomorrow(parsed_day, Utc::now()) {
                return self.fail("图书馆日期选择已过期，请重新选择");
            }
            let sections = self.accept_library_discovery(result)?;
            self.library_seat_section_ids = valid_library_area_ids(&sections.areas);
            self.library_confirmed_seat_windows.clear();
            self.library_confirmed_seats.clear();
            self.extend_library_section_ids(&sections.areas);
            self.library_area_tree_prefetch = None;
            self.last_error = None;
            self.persist_identity_resume_state_after_live_read("library");
            Ok(sections)
        })
        .await
    }

    /// Legacy opening-window shape retained for small deterministic gateways.
    pub async fn load_library_day_segments(
        &mut self,
        section_id: u64,
    ) -> Result<crate::library_read::LibraryDaySegmentsDto, String> {
        self.load_library_day_segments_result(section_id)
            .await
            .map(|result| crate::library_read::LibraryDaySegmentsDto {
                segments: result.segments,
            })
    }

    /// Reads one section's opening windows with a section-bound cache. Seat
    /// availability is intentionally outside this cache path.
    pub async fn load_library_day_segments_result(
        &mut self,
        section_id: u64,
    ) -> Result<LibraryDaySegmentsResultDto, String> {
        self.load_library_day_segments_result_for_date(section_id, None)
            .await
    }

    /// Only returns windows for the requested local date. The full verified
    /// response stays in the account/section cache, while a cache from before
    /// midnight that never covered this date cannot turn into false empty.
    pub async fn load_library_day_segments_for_day_result(
        &mut self,
        section_id: u64,
        day_offset: u8,
    ) -> Result<LibraryDaySegmentsResultDto, String> {
        if day_offset > 1 {
            return self.fail("图书馆日期选择无效");
        }
        let day = campus_date_at(Utc::now())
            .checked_add_days(chrono::Days::new(u64::from(day_offset)))
            .ok_or("图书馆日期选择无效")?
            .format("%Y-%m-%d")
            .to_string();
        self.load_library_day_segments_for_campus_date_result(section_id, day)
            .await
    }

    /// Reads the opening windows for an exact currently supported campus
    /// date, preserving that selector if an authentication handoff crosses
    /// midnight.
    pub(crate) async fn load_library_day_segments_for_campus_date_result(
        &mut self,
        section_id: u64,
        requested_day: String,
    ) -> Result<LibraryDaySegmentsResultDto, String> {
        if section_id == 0 {
            return self.fail("图书馆区域编号无效");
        }
        let parsed_day = NaiveDate::parse_from_str(&requested_day, "%Y-%m-%d")
            .map_err(|_| String::from("图书馆日期选择无效"))?;
        if parsed_day.format("%Y-%m-%d").to_string() != requested_day {
            return self.fail("图书馆日期选择无效");
        }
        if !library_campus_date_is_current_or_tomorrow(parsed_day, Utc::now()) {
            return self.fail("图书馆日期选择已过期，请重新选择");
        }
        let mut result = self
            .load_library_day_segments_result_for_date(section_id, Some(&requested_day))
            .await?;
        if !library_campus_date_is_current_or_tomorrow(parsed_day, Utc::now()) {
            return self.fail("图书馆日期选择已过期，请重新选择");
        }
        result
            .segments
            .retain(|segment| segment.day == requested_day);
        if self.library_seat_hierarchy_active && self.library_seat_section_ids.contains(&section_id)
        {
            self.library_confirmed_seat_windows
                .insert(section_id, result.segments.clone());
        }
        Ok(result)
    }

    async fn load_library_day_segments_result_for_date(
        &mut self,
        section_id: u64,
        required_day: Option<&str>,
    ) -> Result<LibraryDaySegmentsResultDto, String> {
        crate::telemetry::observe("library", "load_library_day_segments_result", async {
            self.allow_live_operation()?;
            if section_id == 0 {
                return self.fail("图书馆区域编号无效");
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None => self.ensure_identity_user_for_live_read().await?,
            };
            let cache = JsonFileCache::<LibraryDaySegmentsCachePayload>::new(
                library_segment_cache_path(&self.cache_path, &user.username, section_id),
                LIBRARY_SEGMENT_CACHE_SCHEMA_VERSION,
                LIBRARY_SEGMENT_CACHE_SERVICE,
            );
            let mut stale_cache = None;
            // The cache file is already account- and section-bound, so it is
            // safe to inspect it before the in-memory area directory has been
            // hydrated. `library_section_ids` belongs to one Runtime only;
            // using it as a cache-read gate made a fresh process discard a
            // valid persisted segment and unnecessarily redo the library
            // handoff. The live path below still requires the section to be
            // present in a verified directory before dispatching a request.
            match cache.read() {
                Ok(Some(envelope))
                    if library_day_segments_cache_payload_is_valid(
                        &envelope.payload,
                        &user.username,
                        section_id,
                    ) && library_segment_cache_is_usable(&envelope.payload.generated_at) =>
                {
                    let payload = envelope.payload;
                    let covers_day = required_day.is_none_or(|day| {
                        payload.segments.iter().any(|segment| segment.day == day)
                            || campus_date_at(payload.generated_at) == campus_date_at(Utc::now())
                    });
                    if covers_day {
                        if library_segment_cache_is_fresh(&payload.generated_at) {
                            self.last_error = None;
                            return Ok(map_library_segment_cache_payload(
                                &payload, "cache", "ready", None,
                            ));
                        }
                        stale_cache = Some(payload);
                    }
                }
                Ok(Some(_)) | Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "library_segment_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                }
            }

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_library_segment_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆时段暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_library_segment_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆时段暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
            }

            if !self.service_session_is_proven(ServiceId::Library) {
                if let Err(error) = self.ensure_info_and_library(&user).await {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_library_segment_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆时段暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
            }
            let Some(adapter) = self.library_adapter.as_ref() else {
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_library_segment_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("图书馆服务会话未建立，当前显示已验证缓存".to_owned()),
                    ));
                }
                return self.fail("图书馆服务会话未建立");
            };
            if !self.library_section_ids.contains(&section_id)
                || (self.library_seat_hierarchy_active
                    && !self.library_seat_section_ids.contains(&section_id))
            {
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_library_segment_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("实时图书馆时段暂时不可用，当前显示已验证缓存".to_owned()),
                    ));
                }
                return Err(self.record_business_failure(
                    "library",
                    "library_read",
                    "library_section_unconfirmed",
                ));
            }
            self.library_area_tree_prefetch = None;
            let mut result = adapter.read_day_segments(section_id).await;
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_service_session(ServiceId::Library);
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Library)
                    .await
                {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_library_segment_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("图书馆时段自动续接失败，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(self.record_error(format!("图书馆时段自动续接失败: {error}")));
                }
                let Some(adapter) = self.library_adapter.as_ref() else {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_library_segment_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("图书馆时段自动续接后会话未建立，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("图书馆时段自动续接后会话未建立");
                };
                if self.library_seat_hierarchy_active
                    && !self.library_seat_section_ids.contains(&section_id)
                {
                    return self.fail("图书馆分区目录已更新，请重新选择");
                }
                result = adapter.read_day_segments(section_id).await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_service_session(ServiceId::Library);
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_library_segment_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("图书馆时段自动续接后仍已过期，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("图书馆时段自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(segments) => {
                    let generated_at = Utc::now();
                    let payload = LibraryDaySegmentsCachePayload {
                        account_scope: cache_account_scope(&user.username),
                        section_id,
                        generated_at,
                        segments: segments.segments.clone(),
                    };
                    if library_day_segments_cache_payload_is_valid(
                        &payload,
                        &user.username,
                        section_id,
                    ) {
                        if let Err(error) = cache.write(&payload) {
                            tracing::warn!(
                                target: "thukit::storage",
                                event = "library_segment_cache_write_failed",
                                reason = "storage_io",
                                error = %error
                            );
                        }
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "library");
                    Ok(map_library_segment_cache_payload(
                        &payload, "live", "ready", None,
                    ))
                }
                Err(error) => {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_library_segment_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时图书馆时段暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    Err(self.record_business_failure(
                        "library",
                        "library_read",
                        error.diagnostic_code(),
                    ))
                }
            }
        })
        .await
    }

    /// Reads seat availability using bounded, validated selectors.
    pub async fn load_library_seats(
        &mut self,
        area_id: u64,
        segment_id: u64,
        day: String,
        start_time: String,
        end_time: String,
    ) -> Result<crate::library_read::LibrarySeatAvailabilityDto, String> {
        crate::telemetry::observe("library", "load_library_seats", async {
            self.allow_live_operation()?;
            self.ensure_library_reader_session().await?;
            if self.library_seat_hierarchy_active
                && !self.library_seat_section_ids.contains(&area_id)
            {
                return Err(self.record_business_failure(
                    "library",
                    "library_read",
                    "library_section_unconfirmed",
                ));
            }
            if self.library_seat_hierarchy_active
                && !self
                    .library_confirmed_seat_windows
                    .get(&area_id)
                    .is_some_and(|windows| {
                        windows.iter().any(|window| {
                            window.id == segment_id
                                && window.day == day
                                && window.start_time == start_time
                                && window.end_time == end_time
                        })
                    })
            {
                return Err(self.record_business_failure(
                    "library",
                    "library_read",
                    "library_segment_unconfirmed",
                ));
            }
            // THU Info advances today's request start to the current campus
            // time. Keeping the original segment start can ask the service
            // for already elapsed seats; the selected window remains bound
            // above to the exact server-proven segment.
            let request_start =
                match library_seat_request_start_at(&day, &start_time, &end_time, Utc::now()) {
                    Ok(start) => start,
                    Err(reason) => return self.fail(reason),
                };
            let Some(adapter) = self.library_adapter.as_ref() else {
                return self.fail("图书馆服务会话未建立");
            };
            self.library_area_tree_prefetch = None;
            let mut result = adapter
                .read_seat_availability(area_id, segment_id, &day, &request_start, &end_time)
                .await;
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_service_session(ServiceId::Library);
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Library)
                    .await
                {
                    return Err(self.record_error(format!("图书馆座位自动续接失败: {error}")));
                }
                let Some(adapter) = self.library_adapter.as_ref() else {
                    return self.fail("图书馆座位自动续接后会话未建立");
                };
                if self.library_seat_hierarchy_active {
                    return self.fail("图书馆座位目录已更新，请重新选择");
                }
                result = adapter
                    .read_seat_availability(area_id, segment_id, &day, &request_start, &end_time)
                    .await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_service_session(ServiceId::Library);
                    return self.fail("图书馆座位自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(seats) => {
                    // The read is this Runtime's only source of truth about
                    // which seats of this exact window are free, so it is
                    // retained under the section *and* the window.  A booking
                    // can then only ever name a seat and an opening window that
                    // the same inventory read returned.
                    self.library_confirmed_seats.insert(
                        (area_id, segment_id),
                        seats
                            .seats
                            .iter()
                            .map(|seat| {
                                (
                                    seat.id,
                                    ConfirmedLibrarySeat {
                                        is_available: seat.is_valid,
                                        area_type: seat.area_type,
                                    },
                                )
                            })
                            .collect(),
                    );
                    self.last_error = None;
                    self.persist_identity_resume_state_after_live_read("library");
                    Ok(seats)
                }
                Err(error) => Err(self.record_business_failure(
                    "library",
                    "library_read",
                    error.diagnostic_code(),
                )),
            }
        })
        .await
    }

    /// One high-level App read. The runtime keeps the section/window proof,
    /// requests and seatId join together; Flutter only renders the result.
    pub async fn load_library_seats_with_sockets(
        &mut self,
        area_id: u64,
        segment_id: u64,
        day: String,
        start_time: String,
        end_time: String,
    ) -> Result<LibrarySeatBrowseResultDto, String> {
        crate::telemetry::observe("library", "load_library_seats_with_sockets", async {
            let seats = self
                .load_library_seats(area_id, segment_id, day, start_time, end_time)
                .await?;
            let (sockets, socket_error) = if seats.seats.is_empty() {
                (None, None)
            } else {
                match self.load_library_socket_status(area_id).await {
                    Ok(statuses) => (Some(statuses), None),
                    Err(error) => (None, Some(error)),
                }
            };
            let merged =
                crate::library_read::join_seats_with_socket_status(seats, sockets.as_ref());
            // This optional source has its own error in the result and in
            // telemetry. It must not become a whole-App authentication error.
            self.last_error = None;
            Ok(LibrarySeatBrowseResultDto {
                seats: merged.seats,
                socket_error,
            })
        })
        .await
    }

    /// Reads the independent socket-status endpoint for one section while
    /// retaining the library handoff's Cookie-aware transport. The socket
    /// service is a separate response contract from seat inventory, so the
    /// returned records are kept as their own DTO and are never merged by
    /// this method.
    pub async fn load_library_socket_status(
        &mut self,
        section_id: u64,
    ) -> Result<crate::library_read::LibrarySocketStatusesDto, String> {
        crate::telemetry::observe("library", "load_library_socket_status", async {
            self.allow_live_operation()?;
            // A library or floor ID can return a syntactically valid [] at
            // this endpoint. Only a discovered seat section is meaningful.
            if section_id == 0 || !self.library_seat_section_ids.contains(&section_id) {
                return Err(self.record_business_failure(
                    "library",
                    "library_read",
                    "library_section_unconfirmed",
                ));
            }
            self.ensure_library_reader_session().await?;
            if !self.library_seat_section_ids.contains(&section_id) {
                return Err(self.record_business_failure(
                    "library",
                    "library_read",
                    "library_section_unconfirmed",
                ));
            }
            let Some(adapter) = self.library_adapter.as_ref() else {
                return self.fail("图书馆服务会话未建立");
            };
            self.library_area_tree_prefetch = None;
            let socket = adapter
                .app_socket_status_adapter()
                .map_err(|error| self.record_error(format!("library socket adapter: {error}")))?;
            // app.cs is independent of the library's WebVPN inventory.
            // Its login/error response cannot revoke the inventory proof or
            // trigger another campus-account handoff.
            let result = socket.read_section_status(section_id).await;
            match result {
                Ok(statuses) => {
                    self.last_error = None;
                    self.persist_identity_resume_state_after_live_read("library");
                    Ok(statuses)
                }
                Err(error) => Err(self.record_business_failure(
                    "library",
                    "library_read",
                    error.diagnostic_code(),
                )),
            }
        })
        .await
    }

    /// Legacy classroom directory shape retained for deterministic gateways.
    pub async fn load_classroom_buildings(&mut self) -> Result<Vec<ClassroomBuildingDto>, String> {
        self.load_classroom_buildings_result()
            .await
            .map(|result| result.buildings)
    }

    /// Reads the slowly changing classroom directory with an account-bound
    /// cache. A cached directory does not prove the current weekly matrix or
    /// the classroom service session; the state method still performs a live
    /// directory read before sending its server-side selector.
    pub async fn load_classroom_buildings_result(
        &mut self,
    ) -> Result<ClassroomBuildingsResultDto, String> {
        self.load_classroom_buildings_result_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_classroom_buildings_result_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<ClassroomBuildingsResultDto, String> {
        crate::telemetry::observe("classroom", "load_classroom_buildings_result", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            let cache = JsonFileCache::<ClassroomBuildingCachePayload>::new(
                classroom_building_cache_path(&self.cache_path, &user.username),
                CLASSROOM_BUILDING_CACHE_SCHEMA_VERSION,
                CLASSROOM_BUILDING_CACHE_SERVICE,
            );
            let mut stale_cache = None;
            match cache.read() {
                Ok(Some(envelope))
                    if classroom_building_cache_payload_is_valid(
                        &envelope.payload,
                        &user.username,
                    ) && classroom_building_cache_is_usable(&envelope.payload.generated_at) =>
                {
                    let payload = envelope.payload;
                    let fresh = classroom_building_cache_is_fresh(&payload.generated_at);
                    if policy == RuntimeReadPolicy::CacheOnly
                        || (fresh && policy != RuntimeReadPolicy::Refresh)
                    {
                        self.classroom_cached_directory = Some(payload.buildings.clone());
                        self.last_error = None;
                        return Ok(map_classroom_building_cache_payload(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != RuntimeReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
                Ok(Some(_)) | Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "classroom_building_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }

            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.classroom_cached_directory = Some(payload.buildings.clone());
                        self.last_error = None;
                        return Ok(map_classroom_building_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时教室楼栋暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.classroom_cached_directory = Some(payload.buildings.clone());
                        self.last_error = None;
                        return Ok(map_classroom_building_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时教室楼栋暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
            }

            if let Err(error) = self.ensure_classroom_reader_session(&user).await {
                if let Some(payload) = stale_cache.take() {
                    self.classroom_cached_directory = Some(payload.buildings.clone());
                    self.last_error = None;
                    return Ok(map_classroom_building_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("实时教室楼栋暂时不可用，当前显示已验证缓存".to_owned()),
                    ));
                }
                return Err(error);
            }
            let Some(list) = self.classroom_buildings.as_ref() else {
                if let Some(payload) = stale_cache.take() {
                    self.classroom_cached_directory = Some(payload.buildings.clone());
                    self.last_error = None;
                    return Ok(map_classroom_building_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("教室服务目录未确认，当前显示已验证缓存".to_owned()),
                    ));
                }
                return self.fail("教室服务会话建立状态未确认");
            };
            let generated_at = Utc::now();
            let payload = ClassroomBuildingCachePayload {
                account_scope: cache_account_scope(&user.username),
                generated_at,
                buildings: map_classroom_buildings(list)
                    .into_iter()
                    .map(|building| ClassroomBuildingCacheRecord {
                        name: building.name,
                        week_number: building.week_number,
                    })
                    .collect(),
            };
            if classroom_building_cache_payload_is_valid(&payload, &user.username) {
                self.classroom_cached_directory = Some(payload.buildings.clone());
                if let Err(error) = cache.write(&payload) {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "classroom_building_cache_write_failed",
                        reason = "storage_io",
                        error = %error
                    );
                }
            }
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "classroom");
            Ok(map_classroom_building_cache_payload(
                &payload, "live", "ready", None,
            ))
        })
        .await
    }

    /// Reads one weekly classroom matrix by the index returned from
    /// `load_classroom_buildings`.  Building selectors and the session proof
    /// stay inside the Rust runtime.
    pub async fn load_classroom_state(
        &mut self,
        building_index: u32,
        week_number: u32,
    ) -> Result<ClassroomStateResultDto, String> {
        crate::telemetry::observe("classroom", "load_classroom_state", async {
            self.allow_live_operation()?;
            let mut user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_classroom_reader_session(&user).await?;
            self.ensure_classroom_directory_matches_cached()?;

            let index = building_index as usize;
            let mut result = {
                let Some(list) = self.classroom_buildings.as_ref() else {
                    return self.fail("教室服务会话未建立");
                };
                if index >= list.buildings.len() {
                    return self.fail("教室楼栋编号无效，请先刷新楼栋列表");
                }
                let Some(adapter) = self.classroom_adapter.as_ref() else {
                    return self.fail("教室服务会话未建立");
                };
                adapter.read_state_from_list(list, index, week_number).await
            };
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_classroom_session();
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    return Err(self.record_error(format!("教室矩阵自动续接失败: {error}")));
                }
                user = self.ensure_identity_user_for_live_read().await?;
                self.ensure_classroom_session(&user).await?;
                self.ensure_classroom_directory_matches_cached()?;
                result = {
                    let Some(list) = self.classroom_buildings.as_ref() else {
                        return self.fail("教室矩阵自动续接后会话未建立");
                    };
                    if index >= list.buildings.len() {
                        return self.fail("教室楼栋编号无效，请先刷新楼栋列表");
                    }
                    let Some(adapter) = self.classroom_adapter.as_ref() else {
                        return self.fail("教室矩阵自动续接后会话未建立");
                    };
                    adapter.read_state_from_list(list, index, week_number).await
                };
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_classroom_session();
                    return self.fail("教室矩阵自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(result) => {
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "classroom");
                    Ok(map_classroom_state(result))
                }
                Err(error) => Err(self.record_business_failure(
                    "classroom",
                    "classroom_read",
                    error.diagnostic_code(),
                )),
            }
        })
        .await
    }

    /// Reads the physical-education test report.
    ///
    /// The service's own "no result" answer is a successful read carrying
    /// `no_result`, never a failure and never a zero-filled record.  Nothing
    /// is cached: the report is a grade-like document, and a stale copy has no
    /// value the caller could not get from the live service.
    pub async fn load_physical_exam_result(&mut self) -> Result<PhysicalExamResultDto, String> {
        crate::telemetry::observe("physical_exam", "load_physical_exam_result", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.apply_reference_academic_stage(&user);
            match self.ensure_physical_exam_reader_session(&user).await {
                Ok(()) => {}
                Err(error) => return Err(error),
            }

            let mut result = {
                let Some(adapter) = self.physical_exam_adapter.as_ref() else {
                    return self.fail("体测成绩服务会话未建立");
                };
                adapter.read_result_with_proof().await
            };
            if result.is_err() {
                let first_read_expired =
                    matches!(&result, Err(error) if error.is_session_expired());
                if let Err(reason) = self
                    .roam_default_after_read_failure(
                        crate::physical_exam_read::PHYSICAL_EXAM_WEBVPN_TARGET,
                    )
                    .await
                {
                    if first_read_expired {
                        self.invalidate_physical_exam_session();
                    }
                    return Err(self.record_business_failure(
                        "physical_exam",
                        "physical_exam_roam",
                        reason,
                    ));
                }
                let Some(adapter) = self.physical_exam_adapter.as_ref() else {
                    return self.fail("体测成绩服务会话未建立");
                };
                result = adapter.read_result_with_proof().await;
            }
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_physical_exam_session();
            }
            match result {
                Ok(read) => {
                    self.physical_exam_proof = Some(read.proof);
                    if !self.physical_exam_service_is_proven() {
                        return self.fail("体测成绩服务会话证明未确认，请重新建立服务会话");
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "physical_exam");
                    Ok(PhysicalExamResultDto {
                        report: read.value,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => Err(self.record_business_failure(
                    "physical_exam",
                    "physical_exam_read",
                    error.diagnostic_code(),
                )),
            }
        })
        .await
    }

    /// Legacy electricity-remainder shape retained for deterministic callers.
    /// Production Flutter uses the result envelope below so a stale fallback
    /// cannot be rendered as a current balance.
    pub async fn load_electricity_remainder(&mut self) -> Result<ElectricityRemainderDto, String> {
        self.load_electricity_remainder_result()
            .await
            .map(|result| ElectricityRemainderDto {
                remainder: result.remainder,
                update_time: result.update_time,
            })
    }

    /// Reads the electricity remainder with a Rust-owned, account-bound cache.
    /// A fresh cache is usable without Identity or INFO proof.  A bounded
    /// stale value is returned only when live recovery/read cannot be
    /// confirmed, and its `source/status/error` fields make that degradation
    /// explicit to the bridge.
    pub async fn load_electricity_remainder_result(
        &mut self,
    ) -> Result<ElectricityRemainderResultDto, String> {
        self.load_electricity_remainder_result_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_electricity_remainder_result_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<ElectricityRemainderResultDto, String> {
        crate::telemetry::observe("electricity", "load_electricity_remainder_result", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            let cache = JsonFileCache::<ElectricityRemainderCachePayload>::new(
                electricity_remainder_cache_path(&self.cache_path, &user.username),
                ELECTRICITY_REMAINDER_CACHE_SCHEMA_VERSION,
                ELECTRICITY_REMAINDER_CACHE_SERVICE,
            );
            let mut stale_cache = None;
            match cache.read() {
                Ok(Some(envelope))
                    if electricity_remainder_cache_payload_is_valid(
                        &envelope.payload,
                        &user.username,
                    ) && electricity_remainder_cache_is_usable(
                        &envelope.payload.generated_at,
                    ) =>
                {
                    let payload = envelope.payload;
                    let fresh = electricity_remainder_cache_is_fresh(&payload.generated_at);
                    if policy == RuntimeReadPolicy::CacheOnly
                        || (fresh && policy != RuntimeReadPolicy::Refresh)
                    {
                        self.last_error = None;
                        return Ok(map_electricity_remainder_cache_payload(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != RuntimeReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
                Ok(Some(_)) | Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "electricity_remainder_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }
            if policy == RuntimeReadPolicy::Refresh {
                self.electricity_remainder_prefetch = None;
            }

            let return_stale = |runtime: &mut Self,
                                stale: &mut Option<ElectricityRemainderCachePayload>,
                                message: &'static str|
             -> Option<ElectricityRemainderResultDto> {
                stale.take().map(|payload| {
                    runtime.last_error = None;
                    map_electricity_remainder_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some(message.to_owned()),
                    )
                })
            };

            // Metadata/expired Identity may select this account's cache,
            // but it cannot authorize the live electricity request. Give
            // the shared Rust recovery gate one chance before deciding
            // that the stale snapshot is the only usable result.
            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(result) = return_stale(
                        self,
                        &mut stale_cache,
                        "实时电费余额暂时不可用，当前显示已验证缓存",
                    ) {
                        return Ok(result);
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(result) = return_stale(
                        self,
                        &mut stale_cache,
                        "实时电费余额暂时不可用，当前显示已验证缓存",
                    ) {
                        return Ok(result);
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
            }

            if let Err(error) = self.ensure_electricity_reader_session(&user).await {
                if let Some(result) = return_stale(
                    self,
                    &mut stale_cache,
                    "电费服务暂时不可用，当前显示已验证缓存",
                ) {
                    return Ok(result);
                }
                return Err(error);
            }

            let result = if let Some(value) = self.electricity_remainder_prefetch.take() {
                Ok((value, None))
            } else {
                let Some(adapter) = self.electricity_adapter.as_ref() else {
                    if let Some(result) = return_stale(
                        self,
                        &mut stale_cache,
                        "电费服务会话未建立，当前显示已验证缓存",
                    ) {
                        return Ok(result);
                    }
                    return self.fail("电费服务会话未建立");
                };
                adapter
                    .read_remainder_with_proof()
                    .await
                    .map(|read| (read.value, Some(read.proof)))
                    .map_err(|error| error)
            };
            // The prefetched value is already the proof-bearing read used
            // to establish the electricity adapter.  Normalize both paths
            // into one value/proof pair before handling expiry.
            let mut value = match result {
                Ok(value) => value,
                Err(error) if error.is_session_expired() => {
                    self.invalidate_electricity_session();
                    if let Err(refresh_error) = self
                        .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                        .await
                    {
                        if let Some(result) = return_stale(
                            self,
                            &mut stale_cache,
                            "电费余额自动续接失败，当前显示已验证缓存",
                        ) {
                            return Ok(result);
                        }
                        return Err(
                            self.record_error(format!("电费余额自动续接失败: {refresh_error}"))
                        );
                    }
                    user = self.ensure_identity_user_for_live_read().await?;
                    if let Err(error) = self.ensure_electricity_session(&user).await {
                        if let Some(result) = return_stale(
                            self,
                            &mut stale_cache,
                            "电费余额自动续接后不可用，当前显示已验证缓存",
                        ) {
                            return Ok(result);
                        }
                        return Err(error);
                    }
                    if let Some(prefetched) = self.electricity_remainder_prefetch.take() {
                        (prefetched, None)
                    } else {
                        let Some(adapter) = self.electricity_adapter.as_ref() else {
                            if let Some(result) = return_stale(
                                self,
                                &mut stale_cache,
                                "电费余额自动续接后会话未建立，当前显示已验证缓存",
                            ) {
                                return Ok(result);
                            }
                            return self.fail("电费余额自动续接后会话未建立");
                        };
                        match adapter.read_remainder_with_proof().await {
                            Ok(read) => (read.value, Some(read.proof)),
                            Err(error) if error.is_session_expired() => {
                                self.invalidate_electricity_session();
                                if let Some(result) = return_stale(
                                    self,
                                    &mut stale_cache,
                                    "电费余额自动续接后仍已过期，当前显示已验证缓存",
                                ) {
                                    return Ok(result);
                                }
                                return self.fail("电费余额自动续接后仍已过期，请重新建立");
                            }
                            Err(error) => {
                                if let Some(result) = return_stale(
                                    self,
                                    &mut stale_cache,
                                    "实时电费余额读取失败，当前显示已验证缓存",
                                ) {
                                    return Ok(result);
                                }
                                return Err(self.record_business_failure(
                                    "electricity",
                                    "electricity_read",
                                    error.diagnostic_code(),
                                ));
                            }
                        }
                    }
                }
                Err(error) => {
                    if let Some(result) = return_stale(
                        self,
                        &mut stale_cache,
                        "实时电费余额读取失败，当前显示已验证缓存",
                    ) {
                        return Ok(result);
                    }
                    return Err(self.record_business_failure(
                        "electricity",
                        "electricity_read",
                        error.diagnostic_code(),
                    ));
                }
            };

            // A prefetched balance already installed its adapter-bound proof.
            // `None` means no replacement proof, not permission to erase it.
            if let Some(proof) = value.1.take() {
                self.electricity_proof = Some(proof);
            }
            if !self.electricity_service_is_proven() {
                return self.fail("电费服务会话证明未确认，请重新建立服务会话");
            }
            let generated_at = Utc::now();
            let payload = ElectricityRemainderCachePayload {
                account_scope: cache_account_scope(&user.username),
                generated_at,
                remainder: value.0.remainder,
                update_time: value.0.update_time.clone(),
            };
            if electricity_remainder_cache_payload_is_valid(&payload, &user.username) {
                if let Err(error) = cache.write(&payload) {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "electricity_remainder_cache_write_failed",
                        reason = "storage_io",
                        error = %error
                    );
                }
            }
            self.last_error = None;
            self.persist_resume_state_after_live_read(&user, "electricity");
            Ok(map_electricity_remainder_cache_payload(
                &payload, "live", "ready", None,
            ))
        })
        .await
    }

    /// Legacy electricity-history shape retained for deterministic gateways.
    pub async fn load_electricity_payment_history(
        &mut self,
    ) -> Result<ElectricityPaymentHistoryDto, String> {
        self.load_electricity_payment_history_result()
            .await
            .map(|result| ElectricityPaymentHistoryDto {
                records: result.records,
                empty: result.empty,
            })
    }

    /// Reads the validated electricity payment history with a bounded,
    /// account-bound cache. A structurally valid empty table is cached as a
    /// real empty history; a missing/replaced table remains an error and can
    /// only fall back to an already validated stale snapshot.
    pub async fn load_electricity_payment_history_result(
        &mut self,
    ) -> Result<ElectricityPaymentHistoryResultDto, String> {
        self.load_electricity_payment_history_result_with_policy(
            RuntimeReadPolicy::PreferFreshCache,
        )
        .await
    }

    pub async fn load_electricity_payment_history_result_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<ElectricityPaymentHistoryResultDto, String> {
        crate::telemetry::observe(
            "electricity",
            "load_electricity_payment_history_result",
            async {
                if policy != RuntimeReadPolicy::CacheOnly {
                    self.allow_live_operation()?;
                }
                let mut user = match self.cache_user_for_read()? {
                    Some(user) => user,
                    None if policy == RuntimeReadPolicy::CacheOnly => {
                        return Err("暂无本地缓存".to_owned());
                    }
                    None => self.ensure_identity_user_for_live_read().await?,
                };
                let cache = JsonFileCache::<ElectricityPaymentHistoryCachePayload>::new(
                    electricity_history_cache_path(&self.cache_path, &user.username),
                    ELECTRICITY_HISTORY_CACHE_SCHEMA_VERSION,
                    ELECTRICITY_HISTORY_CACHE_SERVICE,
                );
                let mut stale_cache = None;
                match cache.read() {
                    Ok(Some(envelope))
                        if electricity_history_cache_payload_is_valid(
                            &envelope.payload,
                            &user.username,
                        ) && electricity_history_cache_is_usable(
                            &envelope.payload.generated_at,
                        ) =>
                    {
                        let payload = envelope.payload;
                        let fresh = electricity_history_cache_is_fresh(&payload.generated_at);
                        if policy == RuntimeReadPolicy::CacheOnly
                            || (fresh && policy != RuntimeReadPolicy::Refresh)
                        {
                            self.last_error = None;
                            return Ok(map_electricity_history_cache_payload(
                                &payload,
                                "cache",
                                if fresh { "ready" } else { "stale" },
                                None,
                            ));
                        }
                        if policy != RuntimeReadPolicy::Refresh {
                            stale_cache = Some(payload);
                        }
                    }
                    Ok(Some(_)) | Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(
                            target: "thukit::storage",
                            event = "electricity_history_cache_read_failed",
                            reason = "cache_unavailable",
                            error = %error
                        );
                    }
                }
                if policy == RuntimeReadPolicy::CacheOnly {
                    return Err("暂无本地缓存".to_owned());
                }

                if !self.service_session_is_proven(ServiceId::Identity) {
                    let recovered = self.try_restore_identity_for_cache_refresh().await;
                    if !recovered {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_electricity_history_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("实时电费缴费记录暂时不可用，当前显示已验证缓存".to_owned()),
                            ));
                        }
                    }
                    if !self.service_session_is_proven(ServiceId::Identity) {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_electricity_history_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("实时电费缴费记录暂时不可用，当前显示已验证缓存".to_owned()),
                            ));
                        }
                    }
                    user = self.ensure_identity_user_for_live_read().await?;
                }

                if let Err(error) = self.ensure_electricity_reader_session(&user).await {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_electricity_history_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("实时电费缴费记录暂时不可用，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(error);
                }
                // A caller choosing history instead of the remainder has moved past
                // the establishment read. Do not serve that older prefetched value
                // from a later remainder action.
                self.electricity_remainder_prefetch = None;
                let mut result = {
                    let Some(adapter) = self.electricity_adapter.as_ref() else {
                        return self.fail("电费服务会话未建立");
                    };
                    adapter.read_payment_history_with_proof().await
                };
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_electricity_session();
                    if let Err(error) = self
                        .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                        .await
                    {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_electricity_history_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("电费缴费记录自动续接失败，当前显示已验证缓存".to_owned()),
                            ));
                        }
                        return Err(self.record_error(format!("电费缴费记录自动续接失败: {error}")));
                    }
                    user = self.ensure_identity_user_for_live_read().await?;
                    if let Err(error) = self.ensure_electricity_session(&user).await {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_electricity_history_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("电费缴费记录自动续接后不可用，当前显示已验证缓存".to_owned()),
                            ));
                        }
                        return Err(error);
                    }
                    self.electricity_remainder_prefetch = None;
                    result = {
                        let Some(adapter) = self.electricity_adapter.as_ref() else {
                            return self.fail("电费缴费记录自动续接后会话未建立");
                        };
                        adapter.read_payment_history_with_proof().await
                    };
                    if matches!(&result, Err(error) if error.is_session_expired()) {
                        self.invalidate_electricity_session();
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_electricity_history_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some(
                                    "电费缴费记录自动续接后仍已过期，当前显示已验证缓存".to_owned(),
                                ),
                            ));
                        }
                        return self.fail("电费缴费记录自动续接后仍已过期，请重新建立");
                    }
                }
                match result {
                    Ok(read) => {
                        self.electricity_proof = Some(read.proof);
                        let generated_at = Utc::now();
                        let records = map_electricity_history_records(read.value)
                            .into_iter()
                            .map(|record| ElectricityPaymentHistoryCacheRecord {
                                source_columns: record.source_columns,
                                sequence: record.sequence,
                                occurred_at: record.occurred_at,
                                amount: record.amount,
                                status: record.status,
                            })
                            .collect::<Vec<_>>();
                        let payload = ElectricityPaymentHistoryCachePayload {
                            account_scope: cache_account_scope(&user.username),
                            generated_at,
                            records,
                        };
                        if electricity_history_cache_payload_is_valid(&payload, &user.username) {
                            if let Err(error) = cache.write(&payload) {
                                tracing::warn!(
                                    target: "thukit::storage",
                                    event = "electricity_history_cache_write_failed",
                                    reason = "storage_io",
                                    error = %error
                                );
                            }
                        }
                        self.last_error = None;
                        self.persist_resume_state_after_live_read(&user, "electricity");
                        Ok(map_electricity_history_cache_payload(
                            &payload, "live", "ready", None,
                        ))
                    }
                    Err(error) => {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_electricity_history_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("实时电费缴费记录暂时不可用，当前显示已验证缓存".to_owned()),
                            ));
                        }
                        Err(self.record_business_failure(
                            "electricity",
                            "electricity_read",
                            error.diagnostic_code(),
                        ))
                    }
                }
            },
        )
        .await
    }

    /// Logs into the current macOS/desktop IPv4 TUNet portal while keeping the
    /// plaintext network password inside Rust.  The portal uses its own
    /// challenge and SRun digest; it does not reuse the identity cookie as a
    /// TUNet credential.
    pub async fn login_tunet(
        &mut self,
        username: String,
        password: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("tunet", "login_tunet", async {
            // Wrap the one-shot secret before any validation or state gate can
            // return early, so every exit path zeroizes the input buffer.
            let password = zeroize::Zeroizing::new(password);
            self.allow_live_operation()?;
            let username = username.trim().to_owned();
            if username.is_empty() {
                return self.fail("请输入校园网账号");
            }
            if password.is_empty() {
                return self.fail("请输入校园网密码");
            }

            let ip = local_ipv4_address().map_err(|error| self.record_error(error))?;
            let config = TunetClientConfig::auth4()
                .map_err(|error| self.record_error(format!("tunet client: {error}")))?;
            let client = TunetClient::with_transport(config, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("tunet client: {error}")))?;
            self.login_tunet_using(username, password, ip, client).await
        })
        .await
    }

    // Keep endpoint selection in the public method and the identical login
    // orchestration independently testable with a loopback-only client.
    async fn login_tunet_using(
        &mut self,
        username: String,
        password: zeroize::Zeroizing<String>,
        ip: String,
        client: TunetClient,
    ) -> Result<CampusRuntimeStatusDto, String> {
        // A new attempt invalidates any earlier disconnect authority. If the
        // portal changes accounts before returning an ambiguous result, the
        // old target must not be reused.
        self.tunet_connection_target = None;
        let params = [("ip", ip.as_str())];
        let response = match client
            .login_with_password_verified(&username, &password, &params)
            .await
        {
            Ok(response) => response,
            Err(error) => {
                return Err(self.record_error(format!("tunet login: {error}")));
            }
        };

        if response.signal != TunetStatusSignal::Positive {
            return self.fail(match response.signal {
                TunetStatusSignal::Negative => "校园网账号或密码错误，请检查后重试",
                TunetStatusSignal::Unknown => "校园网登录状态未确认，请稍后重试",
                TunetStatusSignal::Positive => unreachable!("positive signal handled above"),
            });
        }

        // The verified client already returns the IP/account-bound online
        // status, not the login acknowledgement. A second read can fail after
        // successful login and is neither a stronger nor a required proof.
        let status = response;
        if status.account_binding_conflicts(&username) {
            return self.fail("校园网返回账号与本次登录账号不一致");
        }
        if !status.is_online_proven() {
            return self.fail("校园网登录状态未确认，请稍后重试");
        }

        self.tunet_connection_target = Some(TunetConnectionTarget {
            client,
            username,
            local_ipv4: ip,
        });
        self.last_error = None;
        Ok(self.status())
    }

    /// Reads the portal state for this machine's physical IPv4. This is a
    /// read-only observation and never establishes an SRun login session:
    /// Tsinghua-Secure may already have authenticated at the Wi-Fi layer.
    pub async fn load_tunet_status(&mut self) -> Result<TunetNetworkStatusDto, String> {
        crate::telemetry::observe("tunet", "load_tunet_status", async {
            self.allow_live_operation()?;
            let ip = local_ipv4_address().map_err(|error| self.record_error(error))?;
            let target = self.tunet_connection_target.as_ref();
            let target_username = target
                .filter(|target| target.local_ipv4 == ip)
                .map(|target| target.username.clone());
            let target_client = target
                .filter(|target| target.local_ipv4 == ip)
                .map(|target| target.client.clone());
            if target.is_some() && target_client.is_none() {
                // An address change ends the authority to disconnect the old
                // network target. It does not imply that the new interface is
                // offline, so continue with a read-only observation for its IP.
                self.tunet_connection_target = None;
            }
            let client = if let Some(client) = target_client {
                client
            } else {
                let config = TunetClientConfig::auth4()
                    .map_err(|error| self.record_error(format!("tunet status config: {error}")))?;
                let client = TunetClient::with_transport(config, self.identity.transport().clone())
                    .map_err(|error| self.record_error(format!("tunet status client: {error}")))?;
                client
            };
            self.load_tunet_status_using(client, ip, target_username)
                .await
        })
        .await
    }

    pub async fn load_network_glance(
        &mut self,
        service: String,
    ) -> Result<super::experience::ServiceGlanceDto, String> {
        let (headline, detail, status) = match service.as_str() {
            "usereg" => {
                let value = self.load_usereg_balance().await?;
                (
                    format!("余额 {}", value.account_balance),
                    format!("{} · 已用 {}", value.product_name, value.used_bytes),
                    "ready",
                )
            }
            "tunet" => {
                let value = self.load_tunet_status().await?;
                match value.state.as_str() {
                    "online" if value.online => {
                        ("已连接校园网".into(), "本机网络在线".into(), "ready")
                    }
                    "offline" => ("校园网未连接".into(), "点开连接网络".into(), "ready"),
                    _ => (
                        "连接状态待确认".into(),
                        "点开查看网络状态".into(),
                        "partial",
                    ),
                }
            }
            _ => return Err("该服务没有网络概况".into()),
        };
        Ok(super::experience::ServiceGlanceDto {
            headline,
            detail,
            source: "live".into(),
            status: status.into(),
            generated_at: Utc::now().to_rfc3339(),
        })
    }

    async fn load_tunet_status_using(
        &mut self,
        client: TunetClient,
        ip: String,
        target_username: Option<String>,
    ) -> Result<TunetNetworkStatusDto, String> {
        let record = match client.status(&[("ip", ip.as_str())]).await {
            Ok(record) => record,
            Err(error) => {
                if target_username.is_some() && error.is_authentication_failure() {
                    self.tunet_connection_target = None;
                }
                return Err(self.record_error(format!("tunet status: {error}")));
            }
        };
        let Some(target_username) = target_username else {
            // A portal reply is only an observation for this IP. In
            // particular, it must not grant an account-bound logout.
            let dto = if record.is_online_proven_for_ip(&ip) {
                TunetNetworkStatusDto {
                    state: "online".into(),
                    online: true,
                    signal: "positive".into(),
                }
            } else if record.is_offline_proven_for_ip(&ip) {
                TunetNetworkStatusDto {
                    state: "offline".into(),
                    online: false,
                    signal: "negative".into(),
                }
            } else {
                TunetNetworkStatusDto {
                    state: "unknown".into(),
                    online: false,
                    signal: "unknown".into(),
                }
            };
            self.last_error = None;
            return Ok(dto);
        };
        if record.account_binding_conflicts(&target_username) {
            self.tunet_connection_target = None;
            return self.fail("校园网返回账号与已登录账号不一致，请重新登录");
        }
        let dto = tunet_status_dto(&record);
        if !dto.online {
            if record.is_offline_proven_for_ip(&ip) {
                self.tunet_connection_target = None;
                return self.fail("校园网已离线，请重新登录");
            }
            // An incomplete/contradictory status is neither online proof nor
            // permission to discard an otherwise established network login.
            return self.fail("校园网在线状态未确认，请稍后刷新");
        }
        self.last_error = None;
        Ok(dto)
    }

    /// Explicitly disconnects the portal target established and verified by
    /// this process. The target is consumed before awaiting the one-shot
    /// operation, so an interrupted/unclear result cannot silently replay it.
    pub async fn disconnect_tunet(&mut self) -> Result<TunetNetworkStatusDto, String> {
        crate::telemetry::observe("tunet", "disconnect_tunet", async {
            self.allow_live_operation()?;
            if self.tunet_connection_target.is_none() {
                return self.fail("当前进程没有可验证的校园网断开目标");
            }
            let current_ip = local_ipv4_address().map_err(|error| self.record_error(error))?;
            self.disconnect_tunet_using(current_ip).await
        })
        .await
    }

    async fn disconnect_tunet_using(
        &mut self,
        current_ip: String,
    ) -> Result<TunetNetworkStatusDto, String> {
        let Some(target) = self.tunet_connection_target.take() else {
            return self.fail("当前进程没有可验证的校园网断开目标");
        };
        if current_ip != target.local_ipv4 {
            return self.fail("本机网络地址已变化，请先重新读取当前网络状态");
        }
        let TunetConnectionTarget {
            client,
            username,
            local_ipv4: ip,
        } = target;
        let record = match client
            .disconnect_verified(&username, &[("ip", ip.as_str())])
            .await
        {
            Ok(record) => record,
            Err(error) => return Err(self.record_error(format!("tunet disconnect: {error}"))),
        };
        let dto = tunet_status_dto(&record);
        self.last_error = None;
        Ok(dto)
    }

    /// Reads the card account through the source-aware cache boundary. A
    /// fresh account cache is returned before any card handoff or account
    /// request. A bounded stale value is used only after a live identity/card
    /// read is unavailable, and its provenance remains explicit on the Rust
    /// bridge.
    pub async fn load_campus_card_account_result(
        &mut self,
    ) -> Result<CampusCardAccountResultDto, String> {
        self.load_campus_card_account_result_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn load_campus_card_account_result_with_policy(
        &mut self,
        policy: RuntimeReadPolicy,
    ) -> Result<CampusCardAccountResultDto, String> {
        crate::telemetry::observe("campus_card", "load_campus_card_account_result", async {
            if policy != RuntimeReadPolicy::CacheOnly {
                self.allow_live_operation()?;
            }
            let mut user = match self.cache_user_for_read()? {
                Some(user) => user,
                None if policy == RuntimeReadPolicy::CacheOnly => {
                    return Err("暂无本地缓存".to_owned());
                }
                None if !self.service_session_is_proven(ServiceId::Identity) => {
                    return self.fail("校园卡服务会话未建立");
                }
                None => self.ensure_identity_user_for_live_read().await?,
            };
            let cache = JsonFileCache::<CampusCardAccountCachePayload>::new(
                campus_card_account_cache_path(&self.cache_path, &user.username),
                CAMPUS_CARD_ACCOUNT_CACHE_SCHEMA_VERSION,
                CAMPUS_CARD_ACCOUNT_CACHE_SERVICE,
            );
            let mut stale_cache = None;
            match cache.read() {
                Ok(Some(envelope))
                    if campus_card_account_cache_payload_is_valid(
                        &envelope.payload,
                        &user.username,
                    ) && campus_card_account_cache_is_usable(&envelope.payload.generated_at) =>
                {
                    let payload = envelope.payload;
                    let fresh = campus_card_account_cache_is_fresh(&payload.generated_at);
                    if policy == RuntimeReadPolicy::CacheOnly
                        || (fresh && policy != RuntimeReadPolicy::Refresh)
                    {
                        self.last_error = None;
                        return Ok(map_campus_card_account_cache_payload(
                            &payload,
                            "cache",
                            if fresh { "ready" } else { "stale" },
                            None,
                        ));
                    }
                    if policy != RuntimeReadPolicy::Refresh {
                        stale_cache = Some(payload);
                    }
                }
                Ok(Some(_)) | Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "campus_card_account_cache_read_failed",
                        reason = "cache_unavailable",
                        error = %error
                    );
                }
            }
            if policy == RuntimeReadPolicy::CacheOnly {
                return Err("暂无本地缓存".to_owned());
            }

            // Cache metadata can identify the account to display, but it can
            // never authorize a network request. Cross the live Identity
            // boundary only after the fresh-cache fast path has missed.
            if !self.service_session_is_proven(ServiceId::Identity) {
                let recovered = self.try_restore_identity_for_cache_refresh().await;
                if !recovered {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_campus_card_account_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("统一认证会话未建立，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_campus_card_account_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("统一认证会话未建立，当前显示已验证缓存".to_owned()),
                        ));
                    }
                }
                user = self.ensure_identity_user_for_live_read().await?;
            }

            if !self.service_session_is_proven(ServiceId::CampusCard) {
                let card_context_exists = self.card_session.is_some()
                    || self
                        .coordinator
                        .registry()
                        .snapshot_for(ServiceId::CampusCard)
                        .state
                        != ServiceSessionState::Anonymous
                    || self
                        .automatic_refresh_attempted
                        .contains(&ServiceId::CampusCard)
                    || self
                        .automatic_refresh_results
                        .contains_key(&ServiceId::CampusCard);
                let recovery = if card_context_exists {
                    self.ensure_campus_card_reader_session().await
                } else {
                    // Identity has been proven above. A saved old balance is
                    // only a fallback, not a reason to skip this target's SSO
                    // after primary recovery cleared its in-memory proof.
                    self.ensure_card_session(&user).await
                };
                if let Err(error) = recovery {
                    if crate::telemetry::diagnostic_reason(&error) == "campus_card_account_mismatch"
                    {
                        return Err(error);
                    }
                    if let Some(payload) = stale_cache.take() {
                        return Ok(map_campus_card_account_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some(public_error(error)),
                        ));
                    }
                    return Err(error);
                }
            }

            let Some(client) = self.card_client.clone() else {
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_campus_card_account_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("校园卡服务会话未建立，当前显示已验证缓存".to_owned()),
                    ));
                }
                return self.fail("校园卡服务会话未建立");
            };
            let expected = CampusCardAccountBinding::new(&user.username)
                .map_err(|error| self.record_error(format!("校园卡账号绑定无效: {error}")))?;
            let Some(session) = self.card_session.as_ref() else {
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_campus_card_account_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("校园卡服务会话未建立，当前显示已验证缓存".to_owned()),
                    ));
                }
                return self.fail("校园卡服务会话未建立");
            };
            let mut result = client.read_account_for(session, Some(&expected)).await;
            if matches!(
                &result,
                Err(crate::campus_card_adapter::CampusCardAdapterError::SessionExpired)
            ) {
                self.invalidate_service_session(ServiceId::CampusCard);
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::CampusCard)
                    .await
                {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_campus_card_account_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("校园卡账户自动续接失败，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return Err(self.record_error(format!("校园卡账户自动续接失败: {error}")));
                }
                let Some(session) = self.card_session.as_ref() else {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_campus_card_account_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("校园卡账户自动续接后会话未建立，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("校园卡账户自动续接后会话未建立");
                };
                result = client.read_account_for(session, Some(&expected)).await;
                if matches!(
                    &result,
                    Err(crate::campus_card_adapter::CampusCardAdapterError::SessionExpired)
                ) {
                    self.invalidate_service_session(ServiceId::CampusCard);
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_campus_card_account_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("校园卡账户自动续接后仍已过期，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("校园卡账户自动续接后仍已过期，请重新建立");
                }
            }

            match result {
                Ok(account) => {
                    let payload = CampusCardAccountCachePayload {
                        account_scope: cache_account_scope(&user.username),
                        generated_at: Utc::now(),
                        account,
                    };
                    if !campus_card_account_cache_payload_is_valid(&payload, &user.username) {
                        return self.fail("校园卡账户响应未通过安全校验");
                    }
                    if let Err(error) = cache.write(&payload) {
                        tracing::warn!(
                            target: "thukit::storage",
                            event = "campus_card_account_cache_write_failed",
                            reason = "storage_io",
                            error = %error
                        );
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "campus_card");
                    Ok(map_campus_card_account_cache_payload(
                        &payload, "live", "ready", None,
                    ))
                }
                Err(error) => {
                    let account_mismatch = matches!(
                        &error,
                        crate::campus_card_adapter::CampusCardAdapterError::AccountMismatch
                    );
                    if account_mismatch {
                        // A conflicting account is a binding failure, not a
                        // transient outage. Do not render an old balance when
                        // the current service proof belongs to another user.
                        self.invalidate_service_session(ServiceId::CampusCard);
                    }
                    error.trace_read_failure("load_campus_card_account");
                    let message = format!(
                        "校园卡读取未通过（{}），详见脱敏日志",
                        error.diagnostic_code()
                    );
                    if !account_mismatch {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_campus_card_account_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("实时校园卡账户暂时不可用，当前显示已验证缓存".to_owned()),
                            ));
                        }
                    }
                    self.last_error = Some(message.clone());
                    Err(message)
                }
            }
        })
        .await
    }

    /// Legacy campus-card account shape retained for deterministic gateways.
    /// Production callers should use the source-aware result so a stale
    /// balance cannot be mistaken for a live one.
    pub async fn load_campus_card_account(
        &mut self,
    ) -> Result<crate::campus_card_read::CampusCardAccountDto, String> {
        self.load_campus_card_account_result()
            .await
            .map(|result| result.account)
    }

    /// Legacy campus-card transaction shape retained for deterministic
    /// gateways. The production path carries the query provenance envelope.
    pub async fn load_campus_card_transactions(
        &mut self,
        start_date: String,
        end_date: String,
    ) -> Result<crate::campus_card_read::CampusCardTransactionReport, String> {
        self.load_campus_card_transactions_result(start_date, end_date, "any".to_owned())
            .await
            .map(
                |result| crate::campus_card_read::CampusCardTransactionReport {
                    transactions: result.transactions,
                },
            )
    }

    /// Reads a complete, bounded campus-card transaction window. The bridge
    /// has no page selector or partial-result flag, so a full page cannot be
    /// returned as though it were the complete date range. Read serially and
    /// fail explicitly when completion cannot be established within the cap.
    /// The cache key includes the account, normalized date range, and explicit
    /// transaction type; balance and card status remain live-only.
    pub async fn load_campus_card_transactions_result(
        &mut self,
        start_date: String,
        end_date: String,
        transaction_type: String,
    ) -> Result<CampusCardTransactionsResultDto, String> {
        self.load_campus_card_transactions_result_with_policy(
            start_date,
            end_date,
            transaction_type,
            RuntimeReadPolicy::PreferFreshCache,
        )
        .await
    }

    pub async fn load_campus_card_transactions_result_with_policy(
        &mut self,
        start_date: String,
        end_date: String,
        transaction_type: String,
        policy: RuntimeReadPolicy,
    ) -> Result<CampusCardTransactionsResultDto, String> {
        crate::telemetry::observe(
            "campus_card",
            "load_campus_card_transactions_result",
            async {
                if policy != RuntimeReadPolicy::CacheOnly {
                    self.allow_live_operation()?;
                }
                let mut user = match self.cache_user_for_read()? {
                    Some(user) => user,
                    None if policy == RuntimeReadPolicy::CacheOnly => {
                        return Err("暂无本地缓存".to_owned());
                    }
                    None => self.ensure_identity_user_for_live_read().await?,
                };
                let transaction_type = parse_campus_card_transaction_type(&transaction_type)?;
                const PAGE_SIZE: u16 = 100;
                const MAX_PAGES: u32 = 10;
                let initial_query = CampusCardTransactionQuery::new(
                    &start_date,
                    &end_date,
                    transaction_type,
                    PAGE_SIZE,
                    0,
                )
                .map_err(|error| self.record_error(format!("校园卡交易查询无效: {error}")))?;
                let normalized_start = initial_query.start_date().as_str().to_owned();
                let normalized_end = initial_query.end_date().as_str().to_owned();
                let normalized_type = campus_card_transaction_type_name(transaction_type);
                let cache = JsonFileCache::<CampusCardTransactionCachePayload>::new(
                    campus_card_transaction_cache_path(
                        &self.cache_path,
                        &user.username,
                        &normalized_start,
                        &normalized_end,
                        normalized_type,
                    ),
                    CAMPUS_CARD_TRANSACTION_CACHE_SCHEMA_VERSION,
                    CAMPUS_CARD_TRANSACTION_CACHE_SERVICE,
                );
                let mut stale_cache = None;
                match cache.read() {
                    Ok(Some(envelope))
                        if campus_card_transaction_cache_payload_is_valid(
                            &envelope.payload,
                            &user.username,
                            &normalized_start,
                            &normalized_end,
                            transaction_type,
                        ) && campus_card_transaction_cache_is_usable(
                            &envelope.payload.generated_at,
                        ) =>
                    {
                        let payload = envelope.payload;
                        let fresh = campus_card_transaction_cache_is_fresh(&payload.generated_at);
                        if policy == RuntimeReadPolicy::CacheOnly
                            || (fresh && policy != RuntimeReadPolicy::Refresh)
                        {
                            self.last_error = None;
                            return Ok(map_campus_card_transactions_cache_payload(
                                &payload,
                                "cache",
                                if fresh { "ready" } else { "stale" },
                                None,
                            ));
                        }
                        if policy != RuntimeReadPolicy::Refresh {
                            stale_cache = Some(payload);
                        }
                    }
                    Ok(Some(_)) | Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(
                            target: "thukit::storage",
                            event = "campus_card_transaction_cache_read_failed",
                            reason = "cache_unavailable",
                            error = %error
                        );
                    }
                }
                if policy == RuntimeReadPolicy::CacheOnly {
                    return Err("暂无本地缓存".to_owned());
                }

                if !self.service_session_is_proven(ServiceId::Identity) {
                    let recovered = self.try_restore_identity_for_cache_refresh().await;
                    if !recovered {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_campus_card_transactions_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("校园卡服务会话未建立，当前显示已验证缓存".to_owned()),
                            ));
                        }
                    }
                    if !self.service_session_is_proven(ServiceId::Identity) {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_campus_card_transactions_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("校园卡服务会话未建立，当前显示已验证缓存".to_owned()),
                            ));
                        }
                    }
                    user = self.ensure_identity_user_for_live_read().await?;
                }

                if !self.service_session_is_proven(ServiceId::CampusCard) {
                    // A previous card proof that has expired deserves one
                    // bounded reader-owned refresh before falling back to the
                    // stale transaction window. A first-ever card read is
                    // different: the card target has its own SSO boundary,
                    // so do not initiate that one-time handoff merely because
                    // an old cache exists. The explicit service action can
                    // establish it, after which later expiry is recoverable.
                    let card_context_exists = self.card_session.is_some()
                        || self
                            .coordinator
                            .registry()
                            .snapshot_for(ServiceId::CampusCard)
                            .state
                            != ServiceSessionState::Anonymous
                        || self
                            .automatic_refresh_attempted
                            .contains(&ServiceId::CampusCard)
                        || self
                            .automatic_refresh_results
                            .contains_key(&ServiceId::CampusCard);
                    if card_context_exists {
                        if let Err(error) = self.ensure_campus_card_reader_session().await {
                            if let Some(payload) = stale_cache.take() {
                                self.last_error = None;
                                return Ok(map_campus_card_transactions_cache_payload(
                                    &payload,
                                    "cache",
                                    "stale",
                                    Some("校园卡交易自动续接失败，当前显示已验证缓存".to_owned()),
                                ));
                            }
                            return Err(error);
                        }
                    } else if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_campus_card_transactions_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("校园卡服务会话未建立，当前显示已验证缓存".to_owned()),
                        ));
                    } else {
                        return self.fail("校园卡服务会话未建立");
                    }
                }
                let Some(client) = self.card_client.clone() else {
                    if let Some(payload) = stale_cache.take() {
                        self.last_error = None;
                        return Ok(map_campus_card_transactions_cache_payload(
                            &payload,
                            "cache",
                            "stale",
                            Some("校园卡服务会话未建立，当前显示已验证缓存".to_owned()),
                        ));
                    }
                    return self.fail("校园卡服务会话未建立");
                };
                let mut transactions = Vec::new();
                let mut seen = HashSet::new();
                for page_number in 0..MAX_PAGES {
                    let query = CampusCardTransactionQuery::new(
                        initial_query.start_date().as_str(),
                        initial_query.end_date().as_str(),
                        initial_query.transaction_type(),
                        PAGE_SIZE,
                        page_number,
                    )
                    .map_err(|_| self.record_error("校园卡分页参数无效"))?;
                    let Some(session) = self.card_session.as_ref() else {
                        if let Some(payload) = stale_cache.take() {
                            self.last_error = None;
                            return Ok(map_campus_card_transactions_cache_payload(
                                &payload,
                                "cache",
                                "stale",
                                Some("校园卡服务会话未建立，当前显示已验证缓存".to_owned()),
                            ));
                        }
                        return self.fail("校园卡服务会话未建立");
                    };
                    let report = match client.read_transactions(session, &query).await {
                        Ok(report) => report,
                        Err(crate::campus_card_adapter::CampusCardAdapterError::SessionExpired) => {
                            self.invalidate_service_session(ServiceId::CampusCard);
                            if let Some(payload) = stale_cache.take() {
                                self.last_error = None;
                                return Ok(map_campus_card_transactions_cache_payload(
                                    &payload,
                                    "cache",
                                    "stale",
                                    Some("校园卡交易会话已过期，当前显示已验证缓存".to_owned()),
                                ));
                            }
                            return self.fail("校园卡交易会话已过期，请重新建立");
                        }
                        Err(error) => {
                            if matches!(
                                error,
                                crate::campus_card_adapter::CampusCardAdapterError::AccountMismatch
                            ) {
                                self.invalidate_service_session(ServiceId::CampusCard);
                            }
                            // A later-page failure is an error, never an apparently
                            // complete first-page result. Do not replay the POST.
                            error.trace_read_failure("load_campus_card_transactions");
                            let message = format!(
                                "校园卡读取未通过（{}），详见脱敏日志",
                                error.diagnostic_code()
                            );
                            if let Some(payload) = stale_cache.take() {
                                self.last_error = None;
                                return Ok(map_campus_card_transactions_cache_payload(
                                    &payload,
                                    "cache",
                                    "stale",
                                    Some("实时校园卡流水暂时不可用，当前显示已验证缓存".to_owned()),
                                ));
                            }
                            self.last_error = Some(message.clone());
                            return Err(message);
                        }
                    };
                    if report.len() > usize::from(PAGE_SIZE) {
                        return self.fail("校园卡交易分页响应超出请求范围");
                    }
                    let complete = !report.may_have_next_page(&query);
                    for transaction in report.transactions {
                        if !seen.insert(transaction.transaction_id.clone()) {
                            return self.fail("校园卡交易分页出现重复记录，请缩小日期范围后重试");
                        }
                        transactions.push(transaction);
                    }
                    if complete {
                        let generated_at = Utc::now();
                        let payload = CampusCardTransactionCachePayload {
                            account_scope: cache_account_scope(&user.username),
                            start_date: normalized_start.clone(),
                            end_date: normalized_end.clone(),
                            transaction_type: normalized_type.to_owned(),
                            generated_at,
                            transactions: transactions.clone(),
                        };
                        if campus_card_transaction_cache_payload_is_valid(
                            &payload,
                            &user.username,
                            &normalized_start,
                            &normalized_end,
                            transaction_type,
                        ) {
                            if let Err(error) = cache.write(&payload) {
                                tracing::warn!(
                                    target: "thukit::storage",
                                    event = "campus_card_transaction_cache_write_failed",
                                    reason = "storage_io",
                                    error = %error
                                );
                            }
                        }
                        self.last_error = None;
                        self.persist_resume_state_after_live_read(&user, "campus_card");
                        return Ok(map_campus_card_transactions_cache_payload(
                            &payload, "live", "ready", None,
                        ));
                    }
                }
                if let Some(payload) = stale_cache.take() {
                    self.last_error = None;
                    return Ok(map_campus_card_transactions_cache_payload(
                        &payload,
                        "cache",
                        "stale",
                        Some("校园卡交易结果未完整确认，当前显示已验证缓存".to_owned()),
                    ));
                }
                self.fail("校园卡交易超过单次分页上限，请缩小日期范围；未返回不完整结果")
            },
        )
        .await
    }

    /// Non-secret, local-only state for the independent login form. A stale
    /// image must never authorize another validation or final login POST.
    pub fn usereg_login_phase(&mut self) -> String {
        let valid = self.usereg_pending.as_ref().is_some_and(|pending| {
            pending.created_at.elapsed() < Duration::from_secs(5 * 60)
                && self.service_session_is_proven(ServiceId::Identity)
                && self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Identity)
                    .user
                    .as_ref()
                    == Some(&pending.identity_owner)
                && self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Usereg)
                    .state
                    == ServiceSessionState::Authenticating
                && Arc::ptr_eq(
                    pending.transport.cookie_jar(),
                    self.identity.transport().cookie_jar(),
                )
        });
        if !valid {
            self.cancel_usereg_login();
            return "restart_required".into();
        }
        if self
            .usereg_pending
            .as_ref()
            .is_some_and(|pending| pending.captcha_ready)
        {
            "captcha_ready".into()
        } else {
            "refresh_required".into()
        }
    }

    /// Cancels only the unfinished independent login. Does not log out a
    /// proven USEREG session, the primary identity, or any other service.
    pub fn cancel_usereg_login(&mut self) {
        if self.usereg_pending.take().is_some() {
            self.invalidate_service_session(ServiceId::Usereg);
        }
    }

    /// Updates only the unsubmitted form. Captcha/page binding is independent
    /// of the typed credentials. Never refreshes a captcha or sends a login.
    pub fn update_usereg_login_credentials(
        &mut self,
        username: String,
        password: Option<String>,
    ) -> Result<(), String> {
        if self.usereg_login_phase() == "restart_required" {
            return self.fail("网络自助登录页面已过期，请重新获取验证码");
        }
        let username = username.trim().to_owned();
        let pending = self.usereg_pending.as_mut().expect("pending checked");
        let password = match password {
            Some(password) => password,
            None if username == pending.credentials.username => {
                pending.credentials.password().to_owned()
            }
            None => return Err("修改账号后请填写对应密码".into()),
        };
        pending.credentials = UseregLoginCredentials::new(username, password)
            .map_err(|_| "请填写网络自助账号和密码".to_owned())?;
        Ok(())
    }

    /// Starts the USEREG login dialog.  The page CSRF/public key, credentials,
    /// and shared-cookie transport remain in Rust; Flutter receives only the
    /// validated captcha image needed for human input.
    pub async fn start_usereg_login(
        &mut self,
        username: String,
        password: String,
    ) -> Result<UseregCaptchaDto, String> {
        self.start_usereg_login_with_options(username, password, false)
            .await
    }

    /// Starts one USEREG captcha flow with an explicit, per-login credential
    /// persistence choice. The selected Auth domain remains SelfService.
    pub async fn start_usereg_login_with_options(
        &mut self,
        username: String,
        password: String,
        remember_credentials: bool,
    ) -> Result<UseregCaptchaDto, String> {
        crate::telemetry::observe("usereg", "start_usereg_login", async {
            self.allow_live_operation()?;
            if !self.service_session_is_proven(ServiceId::Identity) {
                return self.fail("请先完成统一认证");
            }
            if self.current_service_second_factor().is_some() {
                return self.fail("请先完成当前服务的二次认证");
            }
            let identity_owner = self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
                .ok_or_else(|| self.record_error("请先完成统一认证"))?;
            let username = username.trim().to_owned();
            if username.is_empty() {
                return self.fail("请输入网络自助账号");
            }
            let password = self
                .resolve_usereg_password(&username, password)
                .map_err(|error| self.record_error(error))?;
            if !remember_credentials
                && self
                    .clear_saved_self_service_credentials(&username)
                    .is_err()
            {
                return self.fail("网络自助凭据存储不可用，无法确认已取消保存");
            }

            // USEREG is WebVPN-mapped even on campus. Identity alone does
            // not prove the portal cookie context needed by its captcha.
            // Reuse the shared bootstrap and its failure/no-replay guard.
            self.ensure_portal_bootstrap(&identity_owner).await?;

            let credentials = UseregLoginCredentials::new(username, password)
                .map_err(|error| self.record_error(format!("USEREG credentials: {error}")))?;
            let base = Url::parse(WEBVPN_BASE_URL)
                .and_then(|url| url.join(USEREG_TARGET_PREFIX))
                .map_err(|error| self.record_error(format!("USEREG base URL: {error}")))?;
            let config = UseregClientConfig::new(base.to_string(), UseregProfile::default())
                .map_err(|error| self.record_error(format!("USEREG config: {error}")))?;
            let adapter = UseregAdapter::new(
                UseregClient::new(config)
                    .map_err(|error| self.record_error(format!("USEREG client: {error}")))?,
            );

            self.self_service_account_username = None;
            self.self_service_account_owner = None;
            if self.usereg_pending.is_some()
                || self.usereg_adapter.is_some()
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Usereg)
                    .state
                    != ServiceSessionState::Anonymous
            {
                self.invalidate_service_session(ServiceId::Usereg);
            }
            self.persist_self_service_selection();
            if let Err(error) = self.coordinator.begin_authentication(ServiceId::Usereg) {
                self.invalidate_service_session(ServiceId::Usereg);
                return Err(self.record_error(format!("USEREG session: {error}")));
            }

            let (page, image) = match adapter
                .prepare_captcha_login(
                    self.identity.transport(),
                    &Uuid::new_v4().simple().to_string(),
                )
                .await
            {
                Ok(context) => context,
                Err(error) => {
                    self.invalidate_service_session(ServiceId::Usereg);
                    return Err(self.record_usereg_failure("start_usereg_login", &error));
                }
            };

            self.usereg_pending = Some(UseregPendingLogin {
                adapter,
                page,
                credentials,
                identity_owner,
                transport: self.identity.transport().clone(),
                created_at: std::time::Instant::now(),
                captcha_ready: true,
                remember_credentials,
            });
            self.last_error = None;
            Ok(map_usereg_captcha(image))
        })
        .await
    }

    /// Refreshes the image while retaining the same USEREG page/session and
    /// credentials.  A refresh does not require another identity login.
    pub async fn refresh_usereg_captcha(&mut self) -> Result<UseregCaptchaDto, String> {
        crate::telemetry::observe("usereg", "refresh_usereg_captcha", async {
            self.allow_live_operation()?;
            if self.usereg_login_phase() == "restart_required" {
                return self.fail("网络自助登录页面已过期，请重新输入账号密码获取验证码");
            }
            let pending = self
                .usereg_pending
                .as_mut()
                .expect("current pending login checked");
            pending.captcha_ready = false;
            let adapter = pending.adapter.clone();
            let image = adapter
                .refresh_captcha_image(
                    self.identity.transport(),
                    &Uuid::new_v4().simple().to_string(),
                )
                .await
                .map_err(|error| {
                    self.invalidate_service_session(ServiceId::Usereg);
                    self.record_usereg_failure("refresh_usereg_captcha", &error)
                })?;
            if let Some(pending) = self.usereg_pending.as_mut() {
                pending.captcha_ready = true;
            }
            self.last_error = None;
            Ok(map_usereg_captcha(image))
        })
        .await
    }

    /// Validates the entered captcha and submits the final USEREG form only
    /// after the portal's AJAX validation accepts it.
    pub async fn complete_usereg_login(
        &mut self,
        verify_code: String,
        sms_code: Option<String>,
    ) -> Result<CampusRuntimeStatusDto, String> {
        self.complete_usereg_login_with_result(verify_code, sms_code)
            .await
            .map(|(status, _)| status)
    }

    /// Completes the explicit captcha flow and reports whether the selected
    /// SelfService credential was durably stored after authentication.
    pub async fn complete_usereg_login_with_result(
        &mut self,
        verify_code: String,
        sms_code: Option<String>,
    ) -> Result<(CampusRuntimeStatusDto, bool), String> {
        crate::telemetry::observe("usereg", "complete_usereg_login", async {
            self.allow_live_operation()?;
            if !self.service_session_is_proven(ServiceId::Identity) {
                self.invalidate_service_session(ServiceId::Usereg);
                return self.fail("请先完成统一认证");
            }
            let verify_code = verify_code.trim().to_owned();
            if verify_code.is_empty() {
                return self.fail("请输入网络自助验证码");
            }
            match self.usereg_login_phase().as_str() {
                "captcha_ready" => {}
                "refresh_required" => {
                    return self.fail("网络自助验证码已失效，请手动刷新图片后重试");
                }
                _ => return self.fail("网络自助登录页面已过期，请重新输入账号密码获取验证码"),
            }
            // Cancellation while validation is in flight also consumes the
            // displayed image; only an explicit refresh can acquire a new one.
            self.usereg_pending
                .as_mut()
                .expect("pending checked")
                .captcha_ready = false;
            let Some(pending) = self.usereg_pending.as_ref() else {
                return self.fail("请先开始网络自助登录");
            };
            let remember_credentials = pending.remember_credentials;
            let identity_owner = pending.identity_owner.clone();
            let adapter = pending.adapter.clone();
            let page = pending.page.clone();
            let credentials = pending.credentials.clone();
            let validation = adapter
                .validate_user(self.identity.transport(), &page, &credentials, &verify_code)
                .await
                .map_err(|error| {
                    self.invalidate_service_session(ServiceId::Usereg);
                    self.record_usereg_failure("usereg_validate_user", &error)
                })?;

            match validation.outcome {
                UseregValidationOutcome::Accepted => {}
                UseregValidationOutcome::CaptchaRejected => {
                    return self.fail("网络自助验证码错误，请刷新后重试");
                }
                UseregValidationOutcome::CredentialsRejected => {
                    self.cancel_usereg_login();
                    return self.fail("网络自助用户名或密码错误，请检查后重试");
                }
                UseregValidationOutcome::SessionExpired => {
                    self.invalidate_service_session(ServiceId::Usereg);
                    return self.fail("网络自助登录页面已过期，请重新输入账号密码获取验证码");
                }
                UseregValidationOutcome::Rejected => {
                    return self.fail("网络自助账号验证未通过，请检查输入后重试");
                }
            }

            let sms_code = sms_code
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            // Validation may be explicitly retried after a rejected captcha.
            // Once the final login is submitted its result is single-use: an
            // ambiguous outcome must not retain material for replay.
            self.usereg_pending = None;
            let result = adapter
                .login_after_validation(
                    self.identity.transport(),
                    &page,
                    &credentials,
                    &verify_code,
                    sms_code,
                    validation,
                )
                .await
                .map_err(|error| {
                    self.invalidate_service_session(ServiceId::Usereg);
                    self.record_usereg_failure("usereg_final_login", &error)
                })?;
            if result.state != UseregAuthenticationState::Authenticated {
                self.invalidate_service_session(ServiceId::Usereg);
                return self.fail(match result.state {
                    UseregAuthenticationState::LoginFailed => {
                        "网络自助用户名或密码错误，请检查后重试"
                    }
                    UseregAuthenticationState::LoginRequired => {
                        "网络自助登录未完成，请检查验证码后重试"
                    }
                    UseregAuthenticationState::NonSuccess
                    | UseregAuthenticationState::Unknown
                    | UseregAuthenticationState::Authenticated => {
                        "网络自助登录状态未确认，请稍后重试"
                    }
                });
            }

            if !result.account_bound {
                // The strong home-page path remains valid for existing
                // deployments. A sparse but authenticated home has already
                // been account-bound through `/users` by the adapter, so it
                // does not need a second home/account round trip here.
                let home_plan = adapter
                    .home_request_plan()
                    .map_err(|error| self.record_error(format!("USEREG home: {error}")))?;
                let home = adapter
                    .client()
                    .execute_success(self.identity.transport(), &home_plan)
                    .await
                    .map_err(|error| {
                        self.invalidate_service_session(ServiceId::Usereg);
                        self.record_error(format!("USEREG home: {error}"))
                    })?;
                let login_required = adapter
                    .client()
                    .is_login_required(
                        home.status,
                        &home.final_url,
                        home.body_text()
                            .map_err(|error| self.record_error(format!("USEREG home: {error}")))?,
                    )
                    .map_err(|error| {
                        self.invalidate_service_session(ServiceId::Usereg);
                        self.record_error(format!("USEREG home: {error}"))
                    })?;
                if login_required {
                    self.invalidate_service_session(ServiceId::Usereg);
                    return self.fail("网络自助服务会话未建立，请重试");
                }

                adapter
                    .confirm_account_username(self.identity.transport(), &credentials.username)
                    .await
                    .map_err(|error| {
                        self.invalidate_service_session(ServiceId::Usereg);
                        self.record_usereg_failure("usereg_account_proof", &error)
                    })?;
            }
            let user = UserIdentity {
                username: credentials.username.clone(),
                display_name: None,
            };
            if let Err(error) =
                self.coordinator
                    .mark_authenticated(ServiceId::Usereg, user, None, None, None)
            {
                self.invalidate_service_session(ServiceId::Usereg);
                return Err(self.record_error(format!("USEREG session: {error}")));
            }
            self.usereg_adapter = Some(adapter);
            self.usereg_pending = None;
            if !self.service_session_is_proven(ServiceId::Usereg) {
                self.invalidate_service_session(ServiceId::Usereg);
                return self.fail("网络自助服务会话建立状态未确认，请稍后重试");
            }
            self.self_service_account_username = Some(credentials.username.clone());
            self.self_service_account_owner = Some(identity_owner.username.clone());
            self.usereg_resume_allowed = true;
            self.last_error = None;
            let credentials_saved = remember_credentials
                && self
                    .save_self_service_credential(&credentials.username, credentials.password())
                    .is_ok();
            self.persist_identity_resume_state_after_live_read("usereg");
            Ok((self.status(), credentials_saved))
        })
        .await
    }

    /// Reads the independently authenticated USEREG account summary.
    pub async fn load_usereg_account(&mut self) -> Result<UseregAccountDto, String> {
        crate::telemetry::observe("usereg", "load_usereg_account", async {
            let account = self
                .read_usereg_with_recovery(
                    "usereg_account",
                    |adapter, transport, expected| async move {
                        adapter
                            .read_account_info_for(&transport, Some(&expected))
                            .await
                    },
                )
                .await?;
            Ok(account.into())
        })
        .await
    }

    /// Reads the currently online USEREG devices. The portal identifiers and
    /// MAC addresses are cached only inside Rust; Flutter receives list indexes
    /// and masked display data for a later disconnect action.
    pub async fn load_usereg_devices(&mut self) -> Result<Vec<UseregDeviceDto>, String> {
        crate::telemetry::observe("usereg", "load_usereg_devices", async {
            let result = self
                .read_usereg_with_recovery("usereg_devices", |adapter, transport, _| async move {
                    adapter.read_online_devices(&transport).await
                })
                .await;
            let devices = match result {
                Ok(devices) => devices,
                Err(error) => {
                    self.clear_usereg_device_targets();
                    return Err(error);
                }
            };
            self.advance_usereg_device_generation();
            self.usereg_devices = devices.clone();
            Ok(devices
                .iter()
                .enumerate()
                .map(|(index, device)| map_usereg_device(index, device))
                .collect())
        })
        .await
    }

    /// SDK-only form of the legacy device read. The generation stays inside
    /// Rust and is paired with opaque DeviceRef values by the engine facade.
    pub(crate) async fn load_usereg_devices_for_sdk(
        &mut self,
    ) -> Result<(u64, Vec<UseregDeviceDto>), String> {
        let devices = self.load_usereg_devices().await?;
        Ok((self.usereg_devices_generation, devices))
    }

    pub(crate) fn usereg_device_reference_is_current(&self, generation: u64, index: u32) -> bool {
        generation == self.usereg_devices_generation
            && self.usereg_devices.get(index as usize).is_some()
    }

    /// Validates a generation-bound SDK reference before delegating to the
    /// compatibility operation. The actual portal identifiers never leave
    /// this Runtime, and a stale reference cannot dispatch a request.
    pub(crate) async fn disconnect_usereg_device_for_sdk(
        &mut self,
        generation: u64,
        index: u32,
    ) -> Result<(), String> {
        if !self.usereg_device_reference_is_current(generation, index) {
            return self.fail("网络自助设备引用已过期，请刷新设备列表");
        }
        self.disconnect_usereg_device(index).await.map(|_| ())
    }

    fn advance_usereg_device_generation(&mut self) {
        self.usereg_devices_generation = self.usereg_devices_generation.wrapping_add(1);
    }

    fn clear_usereg_device_targets(&mut self) {
        self.advance_usereg_device_generation();
        self.usereg_devices.clear();
    }

    /// Reads the authenticated USEREG usage/balance table. A missing table is
    /// reported as unavailable instead of being converted to a zero balance.
    pub async fn load_usereg_balance(&mut self) -> Result<UseregBalanceDto, String> {
        crate::telemetry::observe("usereg", "load_usereg_balance", async {
            let balance = self
                .read_usereg_with_recovery("usereg_balance", |adapter, transport, _| async move {
                    adapter.read_balance(&transport).await
                })
                .await?;
            Ok(balance.into())
        })
        .await
    }

    /// Disconnects one displayed USEREG device by its current list index.
    /// Device identifiers and the CSRF-bound request remain Rust-owned.
    pub async fn disconnect_usereg_device(
        &mut self,
        index: u32,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("usereg", "disconnect_usereg_device", async {
            self.allow_live_operation()?;
            if !self.service_session_is_proven(ServiceId::Usereg) {
                if self.usereg_adapter.is_some()
                    || self
                        .coordinator
                        .registry()
                        .snapshot_for(ServiceId::Usereg)
                        .state
                        != ServiceSessionState::Anonymous
                {
                    self.invalidate_service_session(ServiceId::Usereg);
                }
                return self.fail("网络自助服务会话未建立");
            }
            let Some(adapter) = self.usereg_adapter.clone() else {
                return self.fail("网络自助服务会话未建立");
            };
            let Some(device) = self.usereg_devices.get(index as usize).cloned() else {
                return self.fail("网络自助设备编号无效，请先刷新设备列表");
            };
            let target = UseregDeviceTarget::new(device.id, device.mac)
                .map_err(|error| self.record_error(format!("USEREG device: {error}")))?;
            let result = match adapter
                .disconnect_device(self.identity.transport(), &target)
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    self.clear_usereg_device_targets();
                    if error.is_session_failure() {
                        self.invalidate_service_session(ServiceId::Usereg);
                        self.persist_self_service_selection();
                    }
                    return Err(self.record_error(format!("USEREG disconnect: {error}")));
                }
            };
            if !result.confirmed {
                self.clear_usereg_device_targets();
                return self.fail("网络自助设备断开状态未确认，请稍后重试");
            }
            self.usereg_devices.remove(index as usize);
            // Every handle came from the prior complete list. The successful
            // mutation changes row positions, so invalidate all of them.
            self.advance_usereg_device_generation();
            self.last_error = None;
            Ok(self.status())
        })
        .await
    }

    /// Returns the safe service catalog for this runtime's current sessions.
    ///
    /// The catalog contains only coarse availability and authentication-source
    /// labels. Cookies, tickets, CSRF values, URLs, and response bodies remain
    /// owned by Rust and never cross the Flutter boundary.
    pub fn service_catalog(&self) -> ServiceCatalogDto {
        // A cache-backed capability is a read permission, not a service proof.
        // Resolve the account context locally and let the catalog expose only
        // envelopes that this same runtime would accept in its read methods.
        // An account mismatch or malformed cache therefore fails closed here
        // just as it does at the actual reader boundary.
        let cache_user = self.cache_user_for_read().ok().flatten();
        let cache_capabilities = cache_user
            .as_ref()
            .map(|user| self.cache_capabilities_for_catalog(user))
            .unwrap_or_default();
        let include_registrar_exam_reader = cache_user
            .as_ref()
            .and_then(|user| self.catalog_stage_for_user(user))
            == Some(AcademicStage::Undergraduate);
        let allow_campus_card_readers =
            !self.service_second_factor.as_ref().is_some_and(|pending| {
                pending.target == ServiceSecondFactorTarget::CampusCard
                    && pending
                        .challenge
                        .expires_at
                        .as_ref()
                        .is_some_and(|expires_at| *expires_at <= Utc::now())
            });
        let mut catalog =
            super::service_catalog::list_runtime_service_catalog_with_resolver_and_cache(
                &self.coordinator,
                super::service_catalog::RuntimeServiceProofs {
                    learn: self.service_session_is_proven(ServiceId::Learn),
                    registrar: self.service_session_is_proven(ServiceId::Registrar),
                    info: self.service_session_is_proven(ServiceId::Info),
                    classroom: self.classroom_service_is_proven(),
                    electricity: self.electricity_service_is_proven(),
                    library: self.service_session_is_proven(ServiceId::Library),
                    campus_card: self.service_session_is_proven(ServiceId::CampusCard),
                    usereg: self.service_session_is_proven(ServiceId::Usereg),
                    tunet: self.tunet_connection_target.is_some(),
                },
                self.resolver.is_some(),
                cache_capabilities,
            );
        if !include_registrar_exam_reader && !cache_capabilities.registrar_exams {
            if let Some(registrar) = catalog
                .services
                .iter_mut()
                .find(|entry| entry.id == "registrar")
            {
                registrar
                    .capabilities
                    .retain(|capability| capability.key != "read_exams");
            }
        }
        // Advertise cache-aware read entry points before their first handoff.
        // This is not a successful service status: the read still checks the
        // owner, lease, service proof and authentication/recovery gates.
        if self.status().state == "authenticated"
            && self.service_session_is_proven(ServiceId::Identity)
            && self.allow_live_operation().is_ok()
            && cache_user.is_some()
        {
            super::service_catalog::enable_automatic_readers(
                &mut catalog,
                &self.coordinator,
                include_registrar_exam_reader,
                allow_campus_card_readers,
            );
        }
        if self.can_resume_usereg() && self.service_session_is_proven(ServiceId::Identity) {
            if let Some(entry) = catalog
                .services
                .iter_mut()
                .find(|entry| entry.id == "usereg")
            {
                if entry.availability == "requires_independent_login" {
                    entry.availability = "load_on_demand".into();
                    entry.capabilities.clear();
                    for capability in [
                        crate::service_catalog::ServiceCapability::ReadNetworkAccount,
                        crate::service_catalog::ServiceCapability::ReadNetworkBalance,
                    ] {
                        if !entry
                            .capabilities
                            .iter()
                            .any(|value| value.key == capability.as_str())
                        {
                            entry
                                .capabilities
                                .push(super::service_catalog::map_capability(
                                    capability,
                                    crate::service_catalog::CatalogServiceId::Usereg,
                                ));
                        }
                    }
                }
            }
        }
        if let Some(pending) = self.current_service_second_factor() {
            for entry in &mut catalog.services {
                let affected = match pending.target {
                    ServiceSecondFactorTarget::Portal => matches!(
                        entry.id.as_str(),
                        "info" | "library" | "classroom" | "electricity"
                    ),
                    ServiceSecondFactorTarget::CampusCard => entry.id == "campus_card",
                    ServiceSecondFactorTarget::Electricity => entry.id == "electricity",
                    ServiceSecondFactorTarget::Reserves => entry.id == "reserves",
                    ServiceSecondFactorTarget::LibraryBooking => entry.id == "library",
                    ServiceSecondFactorTarget::LibraryRoom => entry.id == "library_room",
                };
                if affected && entry.availability != "available" {
                    entry.availability = "requires_second_factor".to_owned();
                    entry.capabilities.clear();
                }
            }
        }
        catalog
    }

    /// Computes the cache capabilities that the service catalog may expose.
    /// This is deliberately a pure local probe: it never establishes a
    /// service, reads a private-vault credential, or sends an HTTP request.
    fn cache_capabilities_for_catalog(
        &self,
        user: &UserIdentity,
    ) -> super::service_catalog::RuntimeCacheCapabilities {
        let stage = self.catalog_stage_for_user(user);
        let semester = stage.and_then(|stage| self.catalog_semester_for_user(user, stage));
        let academic = stage.zip(semester.as_deref());

        super::service_catalog::RuntimeCacheCapabilities {
            learn_courses: academic.is_some_and(|(stage, semester)| {
                self.learn_course_cache_is_available_for_catalog(user, stage, semester)
            }),
            learn_announcements: academic.is_some_and(|(stage, semester)| {
                self.learn_announcement_cache_is_available_for_catalog(user, stage, semester)
            }),
            learn_schedule: stage
                .is_some_and(|stage| self.schedule_cache_is_available_for_catalog(user, stage)),
            registrar_grades: academic.is_some_and(|(stage, semester)| {
                self.registrar_grades_cache_is_available_for_catalog(user, stage, semester)
            }),
            registrar_exams: academic.is_some_and(|(stage, semester)| {
                self.registrar_exams_cache_is_available_for_catalog(user, semester, stage)
            }),
            info_news: self.info_news_cache_is_available_for_catalog(&user.username),
            library_areas: self.library_area_cache_is_available_for_catalog(&user.username),
            electricity_history: self
                .electricity_history_cache_is_available_for_catalog(&user.username),
            campus_card_account: self
                .campus_card_account_cache_is_available_for_catalog(&user.username),
            campus_card_transactions: self
                .campus_card_transactions_cache_is_available_for_catalog(&user.username),
        }
    }

    fn catalog_stage_for_user(&self, user: &UserIdentity) -> Option<AcademicStage> {
        if self.stage_detected || self.stage_selection_explicit || !self.stage_auto_detection {
            return Some(self.stage);
        }
        registrar_auth::academic_stage_from_student_id(&user.username)
    }

    fn catalog_semester_for_user(
        &self,
        user: &UserIdentity,
        stage: AcademicStage,
    ) -> Option<String> {
        if self.semester != AUTO_SEMESTER
            && crate::learn::validate_semester_id(&self.semester).is_ok()
        {
            return Some(self.semester.clone());
        }
        let configured = self.semester_config.trim();
        if configured != AUTO_SEMESTER && crate::learn::validate_semester_id(configured).is_ok() {
            return Some(configured.to_owned());
        }
        let cache = JsonFileCache::<LearnSemesterCachePayload>::new(
            learn_semester_cache_path_for_account_stage(&self.cache_path, &user.username, stage),
            LEARN_CACHE_SCHEMA_VERSION,
            LEARN_SEMESTER_CACHE_SERVICE,
        );
        if let Ok(Some(envelope)) = cache.read() {
            if learn_semester_cache_payload_is_valid(&envelope.payload, &user.username, stage) {
                return Some(envelope.payload.semester);
            }
        }

        if let Some(semester) =
            find_learn_course_cache_semester(&self.cache_path, &user.username, stage)
        {
            return Some(semester);
        }

        // Grades or exams may be the only academic data that was persisted
        // before a process restart.  Their Registrar-owned semester pointer
        // and bounded report scan are safe local context sources too; without
        // them the catalog would hide valid cache capabilities and the next
        // page read would unnecessarily enter an authentication path.
        if let Some(semester) =
            read_registrar_current_semester_cache(&self.cache_path, &user.username, stage)
        {
            return Some(semester);
        }
        if let Some(semester) =
            find_registrar_cache_semester(&self.cache_path, &user.username, stage)
        {
            return Some(semester);
        }

        // A process may have persisted an announcement list without retaining
        // the separate current-semester index (for example after a partial
        // cache migration or a cache directory cleanup).  The announcement
        // envelope carries the same account/stage/semester binding and the
        // real course id that was verified before it was written, so it is a
        // safe last-resort context source for the catalog.  This remains a
        // local probe and never turns the catalog into a live Learn request.
        find_learn_announcement_cache(&self.cache_path, &user.username, stage, None, None)
            .map(|payload| payload.semester)
    }

    fn learn_course_cache_is_available_for_catalog(
        &self,
        user: &UserIdentity,
        stage: AcademicStage,
        semester: &str,
    ) -> bool {
        let cache = JsonFileCache::<LearnCourseListCachePayload>::new(
            learn_course_list_cache_path(&self.cache_path, &user.username, semester, stage),
            LEARN_CACHE_SCHEMA_VERSION,
            LEARN_COURSE_LIST_CACHE_SERVICE,
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                learn_course_list_cache_payload_is_valid(
                    &envelope.payload,
                    &user.username,
                    semester,
                    stage,
                ) && learn_course_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    /// Checks every locally stored Learn announcement envelope without asking
    /// `JsonFileCache` to deserialize unrelated cache payloads.  The cache
    /// file name is intentionally an account/context hash, so the catalog
    /// cannot reconstruct a course-specific path from the current course
    /// list.  Reading the generic envelope first keeps this probe read-only:
    /// a valid course, INFO, or schedule cache is never deleted merely
    /// because it is not an announcement payload.
    fn learn_announcement_cache_is_available_for_catalog(
        &self,
        user: &UserIdentity,
        stage: AcademicStage,
        semester: &str,
    ) -> bool {
        find_learn_announcement_cache(
            &self.cache_path,
            &user.username,
            stage,
            Some(semester),
            None,
        )
        .is_some()
    }

    fn schedule_cache_is_available_for_catalog(
        &self,
        user: &UserIdentity,
        stage: AcademicStage,
    ) -> bool {
        find_semester_schedule_cache(
            &self.cache_path,
            &user.username,
            stage,
            (self.semester_config.trim() != AUTO_SEMESTER).then(|| self.semester_config.trim()),
        )
        .is_some()
    }

    fn registrar_grades_cache_is_available_for_catalog(
        &self,
        user: &UserIdentity,
        stage: AcademicStage,
        semester: &str,
    ) -> bool {
        let report_kind = match stage {
            AcademicStage::Undergraduate => Some("first_degree"),
            AcademicStage::Graduate => None,
        };
        let cache = JsonFileCache::<RegistrarGradesCachePayload>::new(
            registrar_grades_cache_path(
                &self.cache_path,
                &user.username,
                semester,
                stage,
                report_kind,
            ),
            REGISTRAR_GRADES_CACHE_SCHEMA_VERSION,
            REGISTRAR_GRADES_CACHE_SERVICE,
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                registrar_grades_cache_payload_is_valid(
                    &envelope.payload,
                    &user.username,
                    semester,
                    stage,
                    report_kind,
                ) && registrar_grades_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    fn registrar_exams_cache_is_available_for_catalog(
        &self,
        user: &UserIdentity,
        semester: &str,
        stage: AcademicStage,
    ) -> bool {
        let cache = JsonFileCache::<RegistrarExamsCachePayload>::new(
            registrar_exams_cache_path(&self.cache_path, &user.username, semester, stage),
            REGISTRAR_EXAMS_CACHE_SCHEMA_VERSION,
            graduate_exams::cache_service(stage),
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                registrar_exams_cache_payload_is_valid(
                    &envelope.payload,
                    &user.username,
                    semester,
                    stage,
                ) && registrar_exams_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    fn library_area_cache_is_available_for_catalog(&self, username: &str) -> bool {
        let cache = JsonFileCache::<LibraryAreaTreeCachePayload>::new(
            library_area_cache_path(&self.cache_path, username),
            LIBRARY_AREA_CACHE_SCHEMA_VERSION,
            LIBRARY_AREA_CACHE_SERVICE,
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                library_area_tree_cache_payload_is_valid(&envelope.payload, username)
                    && library_area_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    fn electricity_history_cache_is_available_for_catalog(&self, username: &str) -> bool {
        let cache = JsonFileCache::<ElectricityPaymentHistoryCachePayload>::new(
            electricity_history_cache_path(&self.cache_path, username),
            ELECTRICITY_HISTORY_CACHE_SCHEMA_VERSION,
            ELECTRICITY_HISTORY_CACHE_SERVICE,
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                electricity_history_cache_payload_is_valid(&envelope.payload, username)
                    && electricity_history_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    fn campus_card_transactions_cache_is_available_for_catalog(&self, username: &str) -> bool {
        let end = campus_date_at(Utc::now());
        let start = end - chrono::Duration::days(6);
        let start = start.format("%Y-%m-%d").to_string();
        let end = end.format("%Y-%m-%d").to_string();
        let transaction_type = CampusCardTransactionType::Any;
        let cache = JsonFileCache::<CampusCardTransactionCachePayload>::new(
            campus_card_transaction_cache_path(
                &self.cache_path,
                username,
                &start,
                &end,
                campus_card_transaction_type_name(transaction_type),
            ),
            CAMPUS_CARD_TRANSACTION_CACHE_SCHEMA_VERSION,
            CAMPUS_CARD_TRANSACTION_CACHE_SERVICE,
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                campus_card_transaction_cache_payload_is_valid(
                    &envelope.payload,
                    username,
                    &start,
                    &end,
                    transaction_type,
                ) && campus_card_transaction_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    fn campus_card_account_cache_is_available_for_catalog(&self, username: &str) -> bool {
        let cache = JsonFileCache::<CampusCardAccountCachePayload>::new(
            campus_card_account_cache_path(&self.cache_path, username),
            CAMPUS_CARD_ACCOUNT_CACHE_SCHEMA_VERSION,
            CAMPUS_CARD_ACCOUNT_CACHE_SERVICE,
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                campus_card_account_cache_payload_is_valid(&envelope.payload, username)
                    && campus_card_account_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    /// Checks only the default INFO list page used by the workspace entry.
    /// This is a local, account-bound cache probe; it never establishes a
    /// service session and never makes the catalog claim that INFO is live.
    fn info_news_cache_is_available_for_catalog(&self, username: &str) -> bool {
        let cache = JsonFileCache::<InfoNewsPageCachePayload>::new(
            info_news_cache_path(
                &self.cache_path,
                username,
                "list",
                1,
                30,
                None,
                None,
                "",
                None,
                false,
            ),
            INFO_NEWS_CACHE_SCHEMA_VERSION,
            INFO_NEWS_CACHE_SERVICE,
        );
        match cache.read() {
            Ok(Some(envelope)) => {
                info_news_cache_payload_is_valid(
                    &envelope.payload,
                    username,
                    "list",
                    1,
                    30,
                    None,
                    None,
                    "",
                    None,
                    false,
                ) && info_news_cache_is_usable(&envelope.payload.generated_at)
            }
            Ok(None) | Err(_) => false,
        }
    }

    /// Re-establishes a downstream session after identity authentication has
    /// already succeeded.
    ///
    /// Primary login normally attempts Learn and Registrar immediately.  A
    /// temporary downstream failure must not force the user to repeat primary
    /// authentication, however, so the service page can call this method to
    /// retry the same identity-owned Cookie session.  The service ID is a
    /// presentation key only; no ticket, Cookie, CSRF value, URL, or response
    /// body crosses the bridge.
    pub async fn establish_service_session(
        &mut self,
        service: String,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("service", "establish_service_session", async {
            self.allow_live_operation()?;
            let service = service.trim();
            if service == "usereg" {
                self.ensure_usereg_session().await?;
                return Ok(self.status());
            }
            if !matches!(
                service,
                "learn"
                    | "registrar"
                    | "info"
                    | "library"
                    | "classroom"
                    | "electricity"
                    | "campus_card"
            ) {
                return self.fail("该服务需要在服务页面完成登录");
            }

            let identity = self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity);
            if identity.state != ServiceSessionState::Authenticated
                || !self.service_session_is_proven(ServiceId::Identity)
            {
                return self.fail("请先完成统一认证");
            }

            if identity.user.is_none() {
                return Err(self.record_error("统一认证会话缺少用户信息"));
            }
            let user = identity
                .user
                .clone()
                .ok_or_else(|| self.record_error("统一认证会话缺少用户信息"))?;
            self.apply_reference_academic_stage(&user);

            // A manual service action is an explicit retry boundary. It may
            // reopen the automatic-refresh gate after the one bounded
            // recovery has completed or failed, while preserving the gate
            // for concurrent readers that did not receive a user action.
            let retry_service = match service {
                "learn" => Some(ServiceId::Learn),
                "registrar" => Some(ServiceId::Registrar),
                "info" => Some(ServiceId::Info),
                "library" => Some(ServiceId::Library),
                // Classroom and electricity share the INFO/WebVPN proof. A
                // manual retry of either child service must reopen the same
                // bounded INFO refresh gate as an explicit INFO retry.
                "classroom" | "electricity" => Some(ServiceId::Info),
                "campus_card" => Some(ServiceId::CampusCard),
                _ => None,
            };
            if service == "electricity" {
                self.recovery
                    .target_handoffs
                    .remove(&ServiceSecondFactorTarget::Electricity);
                self.recovery
                    .target_credentials
                    .remove(&ServiceSecondFactorTarget::Electricity);
            }
            if service == "campus_card" {
                self.pending_card_password = None;
                self.recovery
                    .target_credentials
                    .remove(&ServiceSecondFactorTarget::CampusCard);
            }
            if service == "library" {
                self.recovery
                    .target_handoffs
                    .remove(&ServiceSecondFactorTarget::LibraryBooking);
                self.recovery
                    .target_credentials
                    .remove(&ServiceSecondFactorTarget::LibraryBooking);
            }
            if service == "info" {
                for target in [
                    ServiceSecondFactorTarget::Reserves,
                    ServiceSecondFactorTarget::LibraryRoom,
                ] {
                    self.recovery.target_handoffs.remove(&target);
                    self.recovery.target_credentials.remove(&target);
                }
            }
            if let Some(service) = retry_service {
                // This &mut call starts only after any previous future released
                // the runtime; discard a cancelled future's nesting marker.
                self.service_refresh_depth = 0;
                self.current_recovery_portal_proof = CurrentRecoveryPortalProof::None;
                self.clear_automatic_refresh_state(service);
                self.recovery.awaiting_business.remove(&service);
                if matches!(
                    service,
                    ServiceId::Registrar | ServiceId::Library | ServiceId::Info | ServiceId::Learn
                ) {
                    self.clear_automatic_refresh_state(ServiceId::Info);
                    self.recovery.awaiting_business.remove(&ServiceId::Info);
                    self.portal_failure = None;
                    self.private_credential_attempted = false;
                }
                if service == ServiceId::Registrar {
                    self.clear_automatic_refresh_state(ServiceId::Learn);
                    self.recovery.awaiting_business.remove(&ServiceId::Learn);
                    self.registrar_handoff_failure = None;
                    self.registrar_grade_handoff_failure = None;
                }
                if service == ServiceId::CampusCard {
                    self.card_auth_attempted = false;
                }
            }

            if self.service_needs_portal_bootstrap(service) {
                self.ensure_portal_bootstrap(&user).await?;
            }

            match service {
                "info" => {
                    self.ensure_info_session(&user).await?;
                }
                "library" => {
                    self.ensure_info_and_library(&user).await?;
                }
                "classroom" => {
                    self.ensure_classroom_session(&user).await?;
                }
                "electricity" => {
                    self.ensure_electricity_session(&user).await?;
                }
                "campus_card" => {
                    // The card portal has its own identity SSO and card-session
                    // proof. Keep it independent from optional INFO/library
                    // handoffs so a library outage cannot disable card reads.
                    self.ensure_card_session(&user).await?;
                }
                "learn" => {
                    // An already proven Learn session is usable as-is. Replaying
                    // the handoff here would replace the Learn adapter while
                    // leaving an existing Registrar-backed overview resolver
                    // bound to the previous Learn CSRF/source.
                    let learn_was_reestablished = !self.service_session_is_proven(ServiceId::Learn);
                    if learn_was_reestablished {
                        self.establish_learn_runtime(&user).await?;
                    }
                    // Rebuilding Learn invalidates the combined resolver. If a
                    // Registrar session is still proven, reuse it to rebuild the
                    // resolver immediately instead of leaving the overview
                    // unavailable until a second manual action.
                    if self.service_session_is_proven(ServiceId::Registrar)
                        && (learn_was_reestablished || self.resolver.is_none())
                    {
                        self.establish_registrar_runtime(&user).await?;
                    }
                }
                "registrar" => {
                    // A previously proven Registrar session owns its own cookie
                    // proof and grades adapter. It remains usable when Learn is
                    // temporarily unavailable, so do not demand a new Learn
                    // CSRF or roaming ticket just to confirm that session.
                    let registrar_proven = self.service_session_is_proven(ServiceId::Registrar);
                    if !registrar_proven && !self.service_session_is_proven(ServiceId::Learn) {
                        // Keep the Learn-backed aggregate source current. The
                        // WebVPN Registrar ticket itself comes from INFO's
                        // academic roam, not the direct ALL_ZHJW protocol.
                        self.establish_learn_runtime(&user).await?;
                    }
                    self.establish_registrar_runtime(&user).await?;
                }
                _ => unreachable!("service was validated above"),
            }
            let service_id = match service {
                "learn" => ServiceId::Learn,
                "registrar" => ServiceId::Registrar,
                "info" => ServiceId::Info,
                "library" => ServiceId::Library,
                // Classroom and electricity are INFO/WebVPN applications. Their
                // proof is tracked by the retained adapter below rather than as
                // a second identity/session registry entry.
                "classroom" => ServiceId::Info,
                "electricity" => ServiceId::Info,
                "campus_card" => ServiceId::CampusCard,
                _ => unreachable!("service was validated above"),
            };
            let service_proven = match service {
                "classroom" => self.classroom_service_is_proven(),
                "electricity" => self.electricity_service_is_proven(),
                _ => self.service_session_is_proven(service_id),
            };
            if !service_proven {
                return self.fail("服务会话建立状态未确认，请稍后重试");
            }
            self.persist_resume_state(&user)?;

            self.last_error = None;
            Ok(self.status())
        })
        .await
    }

    /// Restores the primary identity only after an authenticated read has
    /// established that the identity session itself is no longer proven.
    /// Credential fallback remains bounded by the existing trusted-device and
    /// explicit private-vault recovery rules; downstream service handoffs are not
    /// fanned out from this recovery-only path.
    async fn refresh_identity_after_expiry(&mut self) -> Result<(), String> {
        crate::telemetry::timing::phase(crate::telemetry::timing::Phase::SessionRecovery, async {
            let portal_config = self.webvpn_identity_config.clone();
            let config = InfoWebVpnConfig::new(
                portal_config.webvpn_origin().to_string(),
                INFO_TARGET_PREFIX,
            )
            .and_then(|config| {
                config.with_identity_origin(portal_config.identity_origin().to_string())
            })
            .map_err(|_| String::from("portal_resume_config"))?;
            let adapter = InfoSessionAdapter::new(config, self.identity.transport().clone())
                .map_err(|_| String::from("portal_resume_config"))?;
            self.refresh_identity_after_expiry_with_adapter_and_config(&adapter, &portal_config)
                .await
        })
        .await
    }

    /// Revalidates an expired Identity with the Cookie jar already owned by
    /// this Runtime. This is the Reference-compatible recovery order:
    /// current Cookie/account proof first, private credentials only after a
    /// clearly classified login boundary. The adapter/config arguments are
    /// kept as an internal seam for loopback tests; production constructs
    /// them from the validated deployment profile above.
    async fn refresh_identity_after_expiry_with_adapter_and_config(
        &mut self,
        adapter: &InfoSessionAdapter,
        portal_config: &WebVpnIdentityConfig,
    ) -> Result<(), String> {
        self.reopen_safe_login_probe_if_due();
        if self.login_probe_is_cooling_down() {
            return Err(reference_recovery::RETRY_NOTICE.to_owned());
        }
        if self.recovery.login_required {
            return Err(self
                .last_error
                .clone()
                .unwrap_or_else(|| "统一认证会话已过期，请重新登录".to_owned()));
        }
        if self.service_session_is_proven(ServiceId::Identity) {
            return Ok(());
        }
        let service = ServiceId::Identity;
        self.reopen_due_probe(service);
        if let Some(result) = self.automatic_refresh_results.get(&service) {
            return result.clone();
        }
        if !self.automatic_refresh_attempted.insert(service) {
            return Err("统一认证续接结果尚未确认，请重新登录".to_owned());
        }
        let witness = self.identity.transport().replay_fence();
        let result = self
            .refresh_identity_after_expiry_inner(adapter, portal_config)
            .await;
        self.record_recovery_result(service, &result, witness);
        result
    }

    async fn refresh_identity_after_expiry_inner(
        &mut self,
        adapter: &InfoSessionAdapter,
        portal_config: &WebVpnIdentityConfig,
    ) -> Result<(), String> {
        // A response received while Identity is expired must not refresh the
        // durable Cookie snapshot.  The writer is enabled again only after
        // the current portal/account proof promotes Identity below.
        self.identity
            .transport()
            .disable_cookie_snapshot_persistence();
        if self.service_session_is_proven(ServiceId::Identity) {
            return Ok(());
        }
        let snapshot = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        if snapshot.state == ServiceSessionState::Anonymous {
            return Err("统一认证会话未建立，请重新登录".to_owned());
        }
        if snapshot.state == ServiceSessionState::RequiresSecondFactor
            || self.service_second_factor.is_some()
        {
            return Err("统一认证正在等待二次认证，请完成当前验证".to_owned());
        }
        let user = snapshot
            .user
            .clone()
            .or_else(|| {
                self.resume_account_metadata
                    .as_ref()
                    .map(|metadata| UserIdentity {
                        username: metadata.username.clone(),
                        display_name: None,
                    })
            })
            .ok_or_else(|| "统一认证会话已过期，请重新登录".to_owned())?;
        if !matches!(
            snapshot.state,
            ServiceSessionState::Authenticated | ServiceSessionState::Expired
        ) || snapshot.user.as_ref() != Some(&user)
        {
            return Err("统一认证会话账号上下文无效，请重新登录".to_owned());
        }

        // Do not let an old portal checkpoint short-circuit the proof. The
        // current Cookie jar must answer the account-bound portal request in
        // this expiry cycle before Identity can be promoted again.
        self.portal_bootstrapped = false;
        self.portal_csrf = None;
        self.portal_failure = None;
        self.portal_password_required = false;
        match self
            .probe_existing_portal_with_adapter_and_config(&user, true, adapter, portal_config)
            .await
        {
            Ok(()) => {
                self.promote_identity_after_current_cookie_proof(&user)?;
                if self.service_refresh_depth > 0 {
                    // The downstream service refresh is part of the same
                    // bounded recovery chain. Reuse this just-proven portal
                    // CSRF/account boundary instead of probing the shared
                    // portal a second time immediately below.
                    self.current_recovery_portal_proof =
                        CurrentRecoveryPortalProof::CookieRevalidated;
                }
                // Persist only after both the account-bound portal proof and
                // the live Identity transition have succeeded. This also
                // refreshes the resumable Cookie snapshot without ever
                // reading the private credential vault.
                self.persist_resume_state(&user)?;
                self.last_error = None;
                return Ok(());
            }
            Err(reason) if !portal_probe_requires_login(&reason) => {
                // Network, parsing, routing, account-mismatch, and ambiguous
                // one-shot handoff outcomes are not permission to submit a
                // password. Keep the current expiry boundary explicit so a
                // stale-cache caller can fall back without another auth POST.
                return Err(reason);
            }
            Err(reason) => {
                // Only this fixed set of login-boundary classifications may
                // proceed to the separately bounded private-vault recovery.
                self.portal_password_required = true;
                tracing::info!(
                    target: "thukit::auth",
                    event = "identity_cookie_revalidation_requires_credentials",
                    reason
                );
            }
        }

        let status = self
            .recover_restored_session_with_private_credential(&user, false)
            .await?
            .ok_or_else(|| {
                if self.resume_attempt == ResumeAttemptState::RetryableLocalFailure {
                    "THUdo 私有凭证库暂时不可用，请稍后重试".to_owned()
                } else {
                    self.require_identity_login("统一认证会话已过期，请重新登录")
                }
            })?;
        if status.state == "requires_second_factor" {
            return Err("统一认证自动续接需要交互认证，请在登录页完成验证".to_owned());
        }
        if !self.service_session_is_proven(ServiceId::Identity) {
            return Err("统一认证自动续接后状态未确认，请重新登录".to_owned());
        }
        // This method owns only the primary Identity boundary.  The caller
        // that caused the live read must establish its own target service (and
        // therefore its own WebVPN/INFO proof) afterwards. Requiring the
        // portal here made a successful private-vault recovery look like a failure
        // because `finish_authenticated_identity_only` intentionally avoids
        // fanning out into downstream handoffs.
        Ok(())
    }

    /// Promotes an account-matched, portal-proven Identity snapshot back to a
    /// live session. `SessionCoordinator` intentionally does not infer this
    /// transition from a Cookie or a metadata flag, so the promotion happens
    /// only after `probe_existing_portal...` has validated both account and
    /// CSRF evidence.
    fn promote_identity_after_current_cookie_proof(
        &mut self,
        user: &UserIdentity,
    ) -> Result<(), String> {
        let snapshot = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        if !matches!(
            snapshot.state,
            ServiceSessionState::Authenticated | ServiceSessionState::Expired
        ) {
            return Err("统一认证 Cookie 证明前状态无效，请重新登录".to_owned());
        }
        if snapshot.user.as_ref() != Some(user) {
            return Err("统一认证 Cookie 证明账号不一致，请重新登录".to_owned());
        }
        self.coordinator
            .begin_authentication(ServiceId::Identity)
            .map_err(|error| self.record_error(format!("统一认证会话续接失败: {error}")))?;
        self.coordinator
            .mark_authenticated(ServiceId::Identity, user.clone(), None, None, None)
            .map_err(|error| self.record_error(format!("统一认证会话续接失败: {error}")))?;
        self.restored_session = false;
        self.finish_primary_recovery_cycle();
        Ok(())
    }

    async fn ensure_identity_proven_for_read(&mut self) -> Result<(), String> {
        if !self.service_session_is_proven(ServiceId::Identity) {
            let state = self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .state;
            if state != ServiceSessionState::Anonymous {
                self.refresh_identity_after_expiry()
                    .await
                    .map_err(|error| self.record_error(error))?;
            }
        }
        if !self.service_session_is_proven(ServiceId::Identity) {
            return Err(self.record_error("请先完成统一认证"));
        }
        Ok(())
    }

    /// Returns the last account context that is safe to use for a durable
    /// cache lookup.  This deliberately accepts an expired Identity snapshot
    /// or a separately persisted resume metadata record: both can identify
    /// which account-scoped cache belongs to the user, but neither is an
    /// authentication proof and neither may authorize a network request.
    ///
    /// If the two retained contexts disagree, fail closed.  Reading either
    /// account's cache in that situation could expose another user's data
    /// after a partial login/reset or a corrupted resume state.
    fn cache_user_for_read(&self) -> Result<Option<UserIdentity>, String> {
        if self.persist_sessions
            && self
                .recovery_lease
                .as_ref()
                .is_some_and(|lease| lease.check_current().is_ok_and(|current| !current))
        {
            return Err("登录会话已退出或被其他窗口替换，请重新登录".to_owned());
        }
        let identity = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        // A pending/interactive login may carry the typed username while the
        // primary Identity proof is not complete.  That transient value is
        // not a previously authenticated cache scope, so do not let it
        // unlock durable data by itself.
        let identity_user = matches!(
            identity.state,
            ServiceSessionState::Authenticated | ServiceSessionState::Expired
        )
        .then_some(identity.user)
        .flatten();
        let metadata_user = self
            .resume_account_metadata
            .as_ref()
            .map(|metadata| metadata.username.as_str());

        if let (Some(identity_user), Some(metadata_user)) = (identity_user.as_ref(), metadata_user)
        {
            if identity_user.username != metadata_user {
                return Err(String::from("缓存账号上下文不一致，已拒绝读取"));
            }
        }

        Ok(identity_user.or_else(|| {
            self.resume_account_metadata
                .as_ref()
                .map(|metadata| UserIdentity {
                    username: metadata.username.clone(),
                    display_name: None,
                })
        }))
    }

    /// Crosses the live-read authentication boundary after a cache miss.
    /// Keeping this separate from `cache_user_for_read` makes it impossible
    /// for account metadata alone to be mistaken for an authenticated
    /// Identity session.
    async fn ensure_identity_user_for_live_read(&mut self) -> Result<UserIdentity, String> {
        if !self.service_session_is_proven(ServiceId::Identity) {
            self.identity
                .transport()
                .disable_cookie_snapshot_persistence();
            let restored_candidate = self.restored_session;
            // A cache miss is the first point at which a reader needs live
            // Identity proof.  Give the Rust-owned resume boundary one
            // opportunity before reporting "not authenticated": a new
            // Runtime may have only account metadata plus an explicitly saved
            // private credential, or an unproven Cookie snapshot awaiting its
            // portal check.  `try_restore_identity_for_cache_refresh` keeps
            // the consumed/retryable gate and the cookie-first/password
            // boundary shared with startup recovery, so several cache misses
            // cannot replay a one-shot login request.
            let _ = self.try_restore_identity_for_cache_refresh().await;
            if !self.service_session_is_proven(ServiceId::Identity)
                && self.login_probe_is_cooling_down()
            {
                return Err(reference_recovery::RETRY_NOTICE.to_owned());
            }
            if restored_candidate && self.restored_session {
                // The carried Cookie was probed but never promoted to live
                // Identity.  Do not reinterpret an ambiguous/network portal
                // failure as an ordinary expiry: that would bypass the
                // consumed resume gate and probe the same one-shot handoff a
                // second time.  A later explicit retry may reopen the path.
                return Err(self
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "登录状态已恢复，但门户续接未通过验证".to_owned()));
            }
        }
        self.ensure_identity_proven_for_read().await?;
        self.cache_user_for_read()?
            .ok_or_else(|| self.record_error("统一认证会话缺少用户信息"))
    }

    /// Gives a cache-first reader one Rust-owned opportunity to restore an
    /// expired Identity session.  Durable cache metadata identifies which
    /// account may be shown offline, but it never authorizes a network read;
    /// this helper crosses that boundary only when the user previously opted
    /// into the encrypted private credential vault or a Cookie snapshot is
    /// awaiting revalidation.
    ///
    /// Errors are deliberately swallowed by cache readers: their contract is
    /// to return a validated stale value when live recovery is unavailable.
    /// The recovery method itself retains the consumed/retryable distinction,
    /// so calling another cache reader cannot replay an ambiguous auth request.
    async fn try_restore_identity_for_cache_refresh(&mut self) -> bool {
        if self.service_session_is_proven(ServiceId::Identity) {
            return true;
        }
        let credential_opt_in = (self.remember_credentials
            && self.credentials_persisted
            && self.credential_username.is_some())
            || self
                .resume_account_metadata
                .as_ref()
                .is_some_and(|metadata| metadata.credentials_saved);
        if !self.restored_session && !credential_opt_in {
            return false;
        }

        let state = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .state;
        // A restored Cookie snapshot is an unproven startup candidate, not an
        // expired live Identity session.  The startup resume path owns its
        // single portal-proof attempt (and its credential boundary).  If that
        // probe ended in a network/route failure, a later stale-cache read
        // must not reinterpret the failure as Identity expiry and submit the
        // private password.  Calling resume_restored_session again is safe:
        // its consumed gate makes the second call a no-op after the original
        // attempt, while a direct cache read on a not-yet-resumed runtime can
        // still perform that one initial restore.
        let result = if state == ServiceSessionState::Anonymous || self.restored_session {
            self.resume_restored_session().await.map(|_| ())
        } else {
            self.refresh_identity_after_expiry().await
        };
        if let Err(error) = result {
            tracing::debug!(
                target: "thukit::auth",
                event = "cache_identity_resume_unavailable",
                reason = public_error(error)
            );
        }
        self.service_session_is_proven(ServiceId::Identity)
    }

    /// Ensures an academic reader has a live service proof. A first-ever read
    /// may lazily establish the service, while a reader that still has an
    /// expired/previous service context must spend the shared bounded refresh
    /// gate. This keeps stale-cache reads from silently replaying a fresh
    /// handoff every time a page is opened.
    async fn ensure_academic_reader_session(&mut self, service: ServiceId) -> Result<(), String> {
        let service_name = match service {
            ServiceId::Learn => "learn",
            ServiceId::Registrar => "registrar",
            _ => return Err("该服务不支持学术读取续接".to_owned()),
        };
        if self.service_session_is_proven(service) {
            return Ok(());
        }

        let context_exists = self.coordinator.registry().snapshot_for(service).state
            != ServiceSessionState::Anonymous
            || match service {
                ServiceId::Learn => self.learn_source.is_some(),
                ServiceId::Registrar => self.grades_source.is_some() || self.resolver.is_some(),
                _ => false,
            }
            || self.automatic_refresh_attempted.contains(&service)
            || self.automatic_refresh_results.contains_key(&service);

        let _ = context_exists;
        self.refresh_academic_service_after_expiry(service).await?;
        if self.service_session_is_proven(service) {
            Ok(())
        } else {
            Err(format!("{service_name} 服务会话建立状态未确认"))
        }
    }

    fn clear_automatic_refresh_state(&mut self, service: ServiceId) {
        self.automatic_refresh_attempted.remove(&service);
        self.automatic_refresh_results.remove(&service);
        self.recovery.retry_at.remove(&service);
        self.recovery.failure_kinds.remove(&service);
    }

    /// Rebuilds an academic service after the server explicitly reported that
    /// its session expired. Transport, parse, and business failures never
    /// enter this path. The one-shot gate is shared by all screens; failed
    /// results remain available to later readers, while a successful
    /// re-proven service releases the gate for a future expiry cycle.
    async fn refresh_academic_service_after_expiry(
        &mut self,
        service: ServiceId,
    ) -> Result<(), String> {
        self.reopen_due_probe(service);
        if let Some(result) = self.automatic_refresh_results.get(&service).cloned() {
            return match result {
                Ok(()) if self.service_session_is_proven(service) => {
                    self.clear_automatic_refresh_state(service);
                    Ok(())
                }
                Ok(()) => Err("该服务自动续接已消耗且当前会话未重新证明，请手动建立".to_owned()),
                Err(error) => Err(error),
            };
        }
        if !self.automatic_refresh_attempted.insert(service) {
            return Err("该服务正在续接或续接结果未确认，请稍后手动重试".to_owned());
        }
        let witness = self.identity.transport().replay_fence();
        let is_root_service_refresh = self.service_refresh_depth == 0;
        self.service_refresh_depth = self.service_refresh_depth.saturating_add(1);
        let result = self
            .refresh_academic_service_after_expiry_inner(service)
            .await;
        self.service_refresh_depth = self.service_refresh_depth.saturating_sub(1);
        if is_root_service_refresh {
            // Do not let a portal proof obtained for one expiry chain leak
            // into a later, unrelated service expiry.
            self.current_recovery_portal_proof = CurrentRecoveryPortalProof::None;
        }
        self.record_recovery_result(service, &result, witness);
        result
    }

    async fn refresh_academic_service_after_expiry_inner(
        &mut self,
        service: ServiceId,
    ) -> Result<(), String> {
        if !self.service_session_is_proven(ServiceId::Identity) {
            self.refresh_identity_after_expiry().await?;
        }
        let user = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .ok_or_else(|| self.record_error("统一认证会话缺少用户信息"))?;

        match service {
            ServiceId::Learn => self.invalidate_learn_session(),
            ServiceId::Registrar => self.invalidate_registrar_session(),
            _ => return Err("该服务不支持自动学术会话续接".to_owned()),
        }

        // Force one current portal probe unless the Identity expiry recovery
        // has just proven the same portal with the current Cookie jar. In that
        // Cookie-first case the proof and CSRF are already current for this
        // bounded service-refresh chain; probing again would duplicate the
        // shared handoff and can consume a one-shot continuation twice.
        if self.current_recovery_portal_proof != CurrentRecoveryPortalProof::CookieRevalidated {
            self.portal_bootstrapped = false;
            self.portal_csrf = None;
        }
        self.ensure_portal_bootstrap(&user).await?;

        if service == ServiceId::Learn {
            self.establish_learn_runtime(&user).await?;
        } else {
            if !self.service_session_is_proven(ServiceId::Learn) {
                // Registrar depends on Learn. Use the public bounded wrapper
                // for that dependency as well, so a successful Learn proof
                // releases Learn's gate and a failed handoff is shared with
                // other readers instead of being replayed.
                Box::pin(self.refresh_academic_service_after_expiry(ServiceId::Learn)).await?;
            }
            self.establish_registrar_runtime(&user).await?;
        }
        self.persist_resume_state(&user)?;
        self.last_error = None;
        Ok(())
    }

    /// Rebuilds one non-academic service only after its adapter has explicitly
    /// classified a read as an authentication expiry. Failed results are
    /// shared by later readers in this Runtime, so a burst of page loads
    /// cannot repeat a one-time portal/card handoff. A successful refresh
    /// releases its gate after the service proof is rebuilt, allowing the same
    /// service to recover from a later, independent expiry. Ordinary
    /// transport, parser, and business failures never enter this path.
    async fn refresh_nonacademic_service_after_expiry(
        &mut self,
        service: ServiceId,
    ) -> Result<(), String> {
        if !matches!(
            service,
            ServiceId::Info | ServiceId::Library | ServiceId::CampusCard
        ) {
            return Err("该服务不支持自动续接".to_owned());
        }
        self.reopen_due_probe(service);
        if let Some(result) = self.automatic_refresh_results.get(&service).cloned() {
            return match result {
                Ok(()) if self.service_session_is_proven(service) => {
                    self.clear_automatic_refresh_state(service);
                    Ok(())
                }
                Ok(()) => Err("该服务自动续接已消耗且当前会话未重新证明，请手动建立".to_owned()),
                Err(error) => Err(error),
            };
        }
        if !self.automatic_refresh_attempted.insert(service) {
            return Err("该服务正在续接或续接结果未确认，请稍后手动重试".to_owned());
        }
        let witness = self.identity.transport().replay_fence();
        let is_root_service_refresh = self.service_refresh_depth == 0;
        self.service_refresh_depth = self.service_refresh_depth.saturating_add(1);
        let result = self
            .refresh_nonacademic_service_after_expiry_inner(service)
            .await;
        self.service_refresh_depth = self.service_refresh_depth.saturating_sub(1);
        if is_root_service_refresh {
            // Do not let a portal proof obtained for one expiry chain leak
            // into a later, unrelated service expiry.
            self.current_recovery_portal_proof = CurrentRecoveryPortalProof::None;
        }
        self.record_recovery_result(service, &result, witness);
        result
    }

    async fn refresh_nonacademic_service_after_expiry_inner(
        &mut self,
        service: ServiceId,
    ) -> Result<(), String> {
        if !self.service_session_is_proven(ServiceId::Identity) {
            self.refresh_identity_after_expiry().await?;
        }
        let user = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .ok_or_else(|| self.record_error("统一认证会话缺少用户信息"))?;

        match service {
            ServiceId::Info => {
                self.invalidate_service_session(ServiceId::Info);
                // A target INFO session may have expired while the parent
                // portal still looked authenticated.  Force one fresh,
                // account-bound portal probe unless the Identity recovery at
                // the start of this same chain already did exactly that. The
                // probe itself decides whether the trusted cookie
                // continuation is still sufficient.
                if self.current_recovery_portal_proof
                    != CurrentRecoveryPortalProof::CookieRevalidated
                {
                    self.portal_bootstrapped = false;
                    self.portal_csrf = None;
                    self.portal_failure = None;
                }
                self.ensure_portal_bootstrap(&user).await?;
                self.ensure_info_session(&user).await?;
            }
            ServiceId::Library => {
                self.invalidate_service_session(ServiceId::Library);
                if !self.service_session_is_proven(ServiceId::Info) {
                    Box::pin(self.refresh_nonacademic_service_after_expiry(ServiceId::Info))
                        .await?;
                }
                self.establish_info_and_library_fresh(&user).await?;
            }
            ServiceId::CampusCard => {
                self.invalidate_service_session(ServiceId::CampusCard);
                // `card_auth_attempted` protects the initial explicit login
                // from replay.  This bounded expiry path is the sole place
                // that opens one new target handoff after a previously proved
                // card session has actually expired.
                self.card_auth_attempted = false;
                self.ensure_card_session(&user).await?;
            }
            _ => unreachable!("non-academic refresh service was validated above"),
        }
        self.persist_resume_state(&user)?;
        self.last_error = None;
        Ok(())
    }

    pub fn logout(&mut self) -> Result<CampusRuntimeStatusDto, String> {
        let username = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .map(|user| user.username)
            .or_else(|| {
                self.resume_account_metadata
                    .as_ref()
                    .map(|m| m.username.clone())
            })
            .or_else(|| self.credential_username.clone());
        // End the in-memory session and disable its writer before filesystem
        // I/O. Keep the captured lease so stale instances cannot attach to a
        // newer login, and never let cleanup failure retain live credentials.
        self.reset_sessions();
        self.self_service_account_username = None;
        let revoked = if self.persist_sessions {
            crate::session_persistence::revoke_authority(
                &self.persistence_root,
                self.recovery_lease.as_ref(),
                username.as_deref(),
            )
        } else {
            username
                .as_deref()
                .map(|name| crate::credential_store::clear_at_root(&self.persistence_root, name))
                .transpose()
                .map(|_| ())
                .map_err(|_| "credential cleanup failed".to_owned())
        };
        let configured_identity_credential_cleanup = username
            .as_deref()
            .map(|name| {
                crate::credential_store::clear_at_root(&self.credential_store_root, name)
                    .map_err(|_| "credential cleanup failed".to_owned())
            })
            .transpose()
            .map(|_| ());
        let revoked = revoked.and(configured_identity_credential_cleanup);
        // The current runtime has already logged out. The durable tombstone
        // suppresses surviving files; physical cleanup errors remain visible.
        self.recovery_lease = None;
        self.last_error = revoked
            .err()
            .map(|_| "当前会话已退出，但本地凭证清理未完整完成，请检查应用数据目录权限".to_owned());
        Ok(self.status())
    }

    async fn finish_authenticated(&mut self, result: IdentitySessionResult) -> Result<(), String> {
        let outcome = self.finish_authenticated_inner(result).await;
        self.advance_login_services().await;
        // The primary password is needed only while completing this explicit
        // authentication boundary. In standalone verifier mode (`!persist_sessions`),
        // the short-lived process has no private credential vault and must still
        // establish downstream target sessions (portal, electricity, campus card,
        // reserves, library room) in the same run, so keep `primary_password` in
        // memory until the verifier runtime is dropped.
        if self.persist_sessions {
            self.primary_password = None;
        }
        outcome
    }

    /// Completes only the primary identity boundary for an automatic
    /// credential recovery. Downstream handoffs are deliberately left to the
    /// one service read that caused the explicit expiry, so a recovered
    /// identity cannot fan out into duplicate Learn/Registrar/INFO requests.
    async fn finish_authenticated_identity_only(
        &mut self,
        result: IdentitySessionResult,
    ) -> Result<(), String> {
        let outcome = async {
            let user = result
                .snapshot
                .user
                .clone()
                .ok_or_else(|| self.record_error("登录状态缺少用户信息"))?;
            // `IdentitySessionResult` is emitted only after the coordinator
            // has marked Identity authenticated. This completes the current
            // expiry cycle, so a later independent Identity expiry may spend
            // one new bounded private-vault recovery attempt. Keep
            // `private_credential_attempted` untouched: it is a separate
            // per-boundary guard for portal password fallback and must not be
            // replayed merely because the primary recovery succeeded.
            self.finish_primary_recovery_cycle();
            self.apply_reference_academic_stage(&user);
            self.trusted_device_status = result
                .trusted_device
                .as_ref()
                .map(|value| trusted_device_status_name(value.status).to_owned());
            // A recovery that paused for 2FA has already loaded a matching
            // stored credential, but deliberately dropped its plaintext
            // value. Preserve the prior opt-in metadata without trying to
            // save an unavailable password again.
            if !self.credentials_persisted {
                self.persist_opt_in_credential(&user);
            }
            self.persist_resume_state(&user)?;
            Ok::<(), String>(())
        }
        .await;
        self.primary_password = None;
        if outcome.is_ok() {
            self.last_error = None;
        }
        outcome
    }

    async fn finish_authenticated_inner(
        &mut self,
        result: IdentitySessionResult,
    ) -> Result<(), String> {
        let user = result
            .snapshot
            .user
            .clone()
            .ok_or_else(|| self.record_error("登录状态缺少用户信息"))?;
        self.apply_reference_academic_stage(&user);

        self.trusted_device_status = result
            .trusted_device
            .as_ref()
            .map(|value| trusted_device_status_name(value.status).to_owned());
        self.persist_opt_in_credential(&user);
        self.persist_resume_state(&user)?;

        // A standalone verifier owns its downstream request plan. Login must
        // not run unmeasured service reads or consume an App validation marker.
        if !self.persist_sessions {
            return Ok(());
        }

        // In the opt-in macOS debug validation mode, the validator owns every
        // downstream handoff. Do not establish INFO/Learn/Registrar here and
        // immediately retry them again below: that duplicates requests and can
        // consume a one-time identity ticket before the measured attempt.
        if crate::live_validation::enabled() && crate::live_validation::take_request() {
            if self.run_debug_live_validation(&user).await {
                self.persist_resume_state(&user)?;
            }
            return Ok(());
        }

        // The App's explicit login queue includes these prerequisites and
        // resumes after target verification without replaying earlier steps.
        if self.login_services.belongs_to(&user) {
            return Ok(());
        }

        // The top-level WebVPN/identity login is not itself proof that the
        // information-portal side of WebVPN has a usable session. Current
        // public clients perform one explicit target-application identity roam
        // before asking `/wengine-vpn/cookie` for INFO CSRF. Establish that
        // shared prerequisite once before the WebVPN-mapped INFO/Learn stack.
        self.ensure_portal_bootstrap(&user).await?;

        // INFO and the library use the same identity Cookie jar but have a
        // separate WebVPN service handoff.  Attempt this before Learn and
        // Registrar so a temporary academic endpoint failure cannot hide the
        // other authenticated campus services from the shell.
        let info_result = self.ensure_info_session(&user).await;
        let downstream_result = self.finish_downstream_sessions(user.clone()).await;

        if let Err(error) = downstream_result {
            return Err(error);
        }
        if let Err(error) = info_result {
            return Err(error);
        }
        self.persist_resume_state(&user)?;
        self.last_error = None;
        Ok(())
    }

    /// Completes the portal-side SSO stage that sits between top-level
    /// WebVPN/identity authentication and WebVPN-mapped campus applications.
    ///
    /// This is intentionally a runtime capability rather than INFO-specific
    /// parser behavior: both INFO's `/wengine-vpn/cookie` bootstrap and the
    /// WebVPN-mapped Learn deployment depend on the same browser-like session
    /// having completed the target-application identity roam. Restored SSO
    /// first uses its server-selected credential-free trusted-device form;
    /// a verified credential boundary can use the account-bound saved login.
    fn service_needs_portal_bootstrap(&self, service: &str) -> bool {
        match service {
            "learn" => !self.service_session_is_proven(ServiceId::Learn),
            // A proven Learn or Registrar session does not trigger primary
            // reauthentication. Fresh Registrar roam checks the INFO proof
            // separately inside its target-specific handoff.
            "registrar" => {
                !self.service_session_is_proven(ServiceId::Registrar)
                    && !self.service_session_is_proven(ServiceId::Learn)
            }
            "info" => !self.service_session_is_proven(ServiceId::Info),
            "library" => {
                !self.service_session_is_proven(ServiceId::Library)
                    && !self.service_session_is_proven(ServiceId::Info)
            }
            "classroom" => {
                !self.classroom_service_is_proven()
                    && !self.service_session_is_proven(ServiceId::Info)
            }
            "electricity" => {
                !self.electricity_service_is_proven()
                    && !self.service_session_is_proven(ServiceId::Info)
            }
            _ => false,
        }
    }

    async fn ensure_portal_bootstrap(&mut self, user: &UserIdentity) -> Result<(), String> {
        crate::telemetry::timing::phase(crate::telemetry::timing::Phase::ServiceHandoff, async {
            if !self.identity_available_for_portal_probe(user) {
                return self.fail("WebVPN 门户需要先完成统一认证");
            }
            if self.portal_bootstrapped {
                return Ok(());
            }
            if let Some((at, reason)) = &self.portal_failure {
                if at.elapsed() < Duration::from_secs(60) {
                    return Err(reason.clone());
                }
            }
            let result = self.ensure_portal_bootstrap_inner(user).await;
            if result.is_ok() && self.service_refresh_depth > 0 {
                // Share this just-verified portal with nested Learn/Registrar or
                // INFO/Library recovery in the SAME root chain, never a later one.
                self.current_recovery_portal_proof = CurrentRecoveryPortalProof::CookieRevalidated;
            }
            self.portal_failure = match &result {
                Ok(()) => None,
                Err(reason) => Some((std::time::Instant::now(), reason.clone())),
            };
            result
        })
        .await
    }

    async fn ensure_portal_bootstrap_inner(&mut self, user: &UserIdentity) -> Result<(), String> {
        let portal_config = self.webvpn_identity_config.clone();
        let config = self.portal_info_config()?;
        let adapter = InfoSessionAdapter::new(config, self.identity.transport().clone())
            .map_err(|_| String::from("portal_resume_config"))?;
        self.ensure_portal_bootstrap_inner_with_adapter_and_config(user, &adapter, &portal_config)
            .await
    }

    async fn ensure_portal_bootstrap_inner_with_adapter(
        &mut self,
        user: &UserIdentity,
        adapter: &InfoSessionAdapter,
    ) -> Result<(), String> {
        let portal_config = self.webvpn_identity_config.clone();
        self.ensure_portal_bootstrap_inner_with_adapter_and_config(user, adapter, &portal_config)
            .await
    }

    async fn ensure_portal_bootstrap_inner_with_adapter_and_config(
        &mut self,
        user: &UserIdentity,
        adapter: &InfoSessionAdapter,
        portal_config: &WebVpnIdentityConfig,
    ) -> Result<(), String> {
        self.ensure_portal_bootstrap_with_recovery_policy(user, adapter, portal_config, true)
            .await
    }

    async fn ensure_portal_bootstrap_with_recovery_policy(
        &mut self,
        user: &UserIdentity,
        adapter: &InfoSessionAdapter,
        portal_config: &WebVpnIdentityConfig,
        allow_primary_recovery: bool,
    ) -> Result<(), String> {
        if self.portal_bootstrapped {
            return Ok(());
        }
        if !self.identity_available_for_portal_probe(user) {
            return self.fail("WebVPN 门户需要先完成统一认证");
        }
        self.allow_new_identity_handoff()?;
        // A fresh in-memory password is not a reason to discard useful SSO
        // cookies. Always prove carried target cookies before a target login.
        trace_session_reuse("webvpn", "probe_existing");
        let reason = match self
            .probe_existing_portal_with_adapter_and_config(user, true, adapter, portal_config)
            .await
        {
            Ok(()) => {
                trace_session_reuse("webvpn", "cookies_verified");
                return Ok(());
            }
            Err(reason) => reason,
        };
        self.portal_password_required = portal_probe_requires_login(&reason);
        let mut boundary = crate::portal_resume::recovery_boundary(&reason);
        if boundary == Some(crate::portal_resume::RecoveryBoundary::WebVpn)
            && !allow_primary_recovery
        {
            // The just-completed primary handoff proves only WebVPN. The
            // mapped resource can still send /login until INFO is roamed.
            // Reference always establishes that fixed target after primary
            // login; never start a second primary recovery for this response.
            boundary = Some(crate::portal_resume::RecoveryBoundary::Info);
        }
        if reason == "portal_resume_second_factor_required" {
            // The server already presented a challenge during its cookie SSO
            // continuation. Do not replace it with another password request.
            return self
                .pause_for_service_second_factor(ServiceSecondFactorTarget::Portal)
                .await;
        }
        let mut boundary_password = None;
        let mut trusted_boundary_consumed = false;
        if self.primary_password.is_none() {
            let recovery_result = if let Some(boundary) = boundary {
                trusted_boundary_consumed = true;
                crate::portal_resume::recover_boundary(
                    self.identity.identity(),
                    &self.fingerprint,
                    portal_config,
                    INFO_TARGET_PREFIX,
                    boundary,
                )
                .await
                .map_err(str::to_owned)
            } else {
                Err(reason.clone())
            };
            let current_reason = match recovery_result {
                Ok(()) => match self
                    .probe_existing_portal_with_adapter_and_config(
                        user,
                        false,
                        adapter,
                        portal_config,
                    )
                    .await
                {
                    Ok(()) => return Ok(()),
                    Err(current) => current,
                },
                Err(current) => current,
            };
            if current_reason == "portal_resume_second_factor_required" {
                return self
                    .pause_for_service_second_factor(ServiceSecondFactorTarget::Portal)
                    .await;
            }
            self.portal_password_required =
                portal_recovery_error_allows_private_credential(&current_reason)
                    || portal_probe_requires_login(&current_reason);
            if !self.portal_password_required {
                // The last result, not the earlier login marker, controls
                // credential permission. An outage/unknown handoff stays final.
                return Err(current_reason);
            }
            if boundary == Some(crate::portal_resume::RecoveryBoundary::WebVpn)
                && current_reason != "portal_identity_target_password_form"
            {
                // The gateway and INFO are separate authentication boundaries.
                // A fixed INFO-app login cannot repair an expired WebVPN jar.
                // Discover the current gateway app and use the existing bounded
                // primary recovery, only after cookie/trusted-device recovery
                // explicitly returned a credential boundary.
                let status =
                    Box::pin(self.recover_restored_session_with_private_credential(user, false))
                        .await?
                        .ok_or_else(|| {
                            if self.resume_attempt == ResumeAttemptState::RetryableLocalFailure {
                                self.record_error("THUdo 私有凭证库暂时不可用，请稍后重试")
                            } else {
                                self.require_identity_login("统一认证会话已过期，请重新登录")
                            }
                        })?;
                if status.state == "requires_second_factor" {
                    return Err("统一认证自动续接需要交互认证，请在登录页完成验证".to_owned());
                }
                if !self.service_session_is_proven(ServiceId::Identity) {
                    return Err(
                        self.require_identity_login("统一认证自动续接后状态未确认，请重新登录")
                    );
                }
                // Primary recovery replaced the transport. Do not prove INFO
                // through an adapter still holding the expired Cookie jar.
                // Keep this attempt consumed until current account/CSRF proof;
                // a failed follow-up cannot start another primary login.
                self.credential_recovery_attempted = true;
                let renewed_adapter = InfoSessionAdapter::new(
                    adapter.config().clone(),
                    self.identity.transport().clone(),
                )
                .map_err(|_| String::from("portal_resume_config"))?;
                let result = Box::pin(self.ensure_portal_bootstrap_with_recovery_policy(
                    user,
                    &renewed_adapter,
                    portal_config,
                    false,
                ))
                .await;
                return result.map_err(|reason| {
                    if portal_probe_requires_login(&reason) {
                        self.require_identity_login("WebVPN 自动续接后仍要求登录，请重新登录")
                    } else {
                        reason
                    }
                });
            }
            boundary_password = self.load_private_credential_for_boundary(&user.username);
            if boundary_password.is_none() {
                if self.credential_storage_warning.is_some() && !self.private_credential_attempted {
                    return Err(self.record_error("THUdo 私有凭证库暂时不可用，请稍后重试"));
                }
                return Err(self.require_identity_login("统一认证会话已过期，请重新登录"));
            }
        }
        if !self.portal_password_required {
            trace_session_reuse("webvpn", "no_reauthentication");
            return Err(reason);
        }
        trace_session_reuse("webvpn", "target_auth_required");
        let login_path = format!("/do/off/ui/auth/login/form/{PORTAL_ID_APP_ID}");
        let mut page = self
            .identity
            .identity()
            .fetch_login_page_at_path(&login_path)
            .await
            .map_err(|_| self.record_error("WebVPN 门户网络连接失败，请稍后重试"))?;
        let identity_client = self.identity.identity().client().clone();
        let mut trusted_continued = false;
        if !trusted_boundary_consumed
            && portal_target_from_identity_evidence(
                &identity_client,
                &page.final_url,
                page.status,
                page.redirect_location.as_ref(),
                page.body(),
            )
            .is_none()
        {
            if let Some(continuation) = self
                .identity
                .identity()
                .continue_service_check_single(&page, &self.fingerprint)
                .await
                .map_err(|_| self.record_error("WebVPN 门户免密码续接网络失败，请稍后重试"))?
            {
                page = continuation;
                trusted_continued = true;
            }
        }
        let target = if let Some(target) = portal_target_from_identity_evidence(
            &identity_client,
            &page.final_url,
            page.status,
            page.redirect_location.as_ref(),
            page.body(),
        ) {
            // The already-authenticated identity session can immediately
            // produce the target-app handoff. In that shape a second password
            // POST is unnecessary and can even replace a valid one-time SSO
            // continuation with a fresh login page.
            target
        } else {
            if !page.status.is_success() {
                return Err(self.record_error("WebVPN 门户登录页响应异常，请稍后重试"));
            }
            if trusted_continued {
                if identity_client
                    .parse_login_page(page.body())
                    .second_factor_marker
                    .is_some()
                {
                    return self
                        .pause_for_service_second_factor(ServiceSecondFactorTarget::Portal)
                        .await;
                }
                return Err(self.record_error("WebVPN 门户免密码续接未确认，已保留其他会话"));
            }
            if portal_fresh_entry_has_terminal_failure(&identity_client, page.body()) {
                return Err(self.record_error("WebVPN 门户目标登录页状态未确认，请稍后重试"));
            }
            let evidence = identity_client.parse_login_page(page.body());
            if evidence.second_factor_marker.is_some() {
                return self
                    .pause_for_service_second_factor(ServiceSecondFactorTarget::Portal)
                    .await;
            }
            if !evidence.has_login_form {
                return self.fail("WebVPN 门户登录页格式异常，请稍后重试");
            }
            let public_key = evidence
                .sm2_public_key
                .ok_or_else(|| self.record_error("WebVPN 门户登录页格式异常，请稍后重试"))?
                .value;
            let password = self
                .primary_password
                .clone()
                .or(boundary_password)
                .ok_or_else(|| self.require_identity_login("统一认证会话已过期，请重新登录"))?;
            let wire_password = encrypt_password(&password, &public_key)
                .map_err(|_| self.record_error("WebVPN 门户登录加密失败，请稍后重试"))?;
            let input = portal_roam_login_input(&user.username, &wire_password, &self.fingerprint);
            let response = self
                .identity
                .identity()
                .submit_login_for_app_id(PORTAL_ID_APP_ID, input)
                .await
                .map_err(|_| self.record_error("WebVPN 门户网络连接失败，请稍后重试"))?;
            if !response.status.is_success() && !response.status.is_redirection() {
                return Err(self.record_error("WebVPN 门户登录响应异常，请稍后重试"));
            }
            let response_page = identity_client.parse_login_page(response.body());
            if response_page.second_factor_marker.is_some() {
                return self
                    .pause_for_service_second_factor(ServiceSecondFactorTarget::Portal)
                    .await;
            }
            if response_page
                .failure
                .as_ref()
                .is_some_and(|failure| failure.reason == LoginFailureReason::InvalidCredentials)
            {
                self.record_identity_session_error(IdentitySessionError::LoginFailed {
                    reason: LoginFailureReason::InvalidCredentials,
                });
                return Err(self.require_identity_login("统一认证凭证已失效，请重新登录"));
            }
            if response_page
                .failure
                .as_ref()
                .is_some_and(|failure| failure.reason != LoginFailureReason::Generic)
            {
                return Err(self.record_error("WebVPN 门户凭证提交状态未确认，请稍后重试"));
            }
            portal_target_from_submitted_identity_evidence(
                &identity_client,
                &response.final_url,
                response.status,
                response.redirect_location.as_ref(),
                response.body(),
            )
            .ok_or_else(|| self.record_error("WebVPN 门户未返回目标服务跳转"))?
        };
        self.finish_portal_target_with_adapter(user, target, adapter, portal_config)
            .await
    }

    async fn finish_portal_target(
        &mut self,
        user: &UserIdentity,
        target: Url,
    ) -> Result<(), String> {
        let portal_config = self.webvpn_identity_config.clone();
        let config = self.portal_info_config()?;
        let adapter = InfoSessionAdapter::new(config, self.identity.transport().clone())
            .map_err(|_| String::from("portal_resume_config"))?;
        self.finish_portal_target_with_adapter(user, target, &adapter, &portal_config)
            .await
    }

    async fn finish_portal_target_with_adapter(
        &mut self,
        user: &UserIdentity,
        target: Url,
        adapter: &InfoSessionAdapter,
        portal_config: &WebVpnIdentityConfig,
    ) -> Result<(), String> {
        debug_portal_handoff("selected-target", None, &target, None);
        let info_origin = Url::parse(INFO_DIRECT_ORIGIN)
            .map_err(|_| self.record_error("WebVPN 门户目标配置无效"))?;
        let oauth =
            if crate::portal_resume::validated_info_broker(&target, portal_config, &info_origin) {
                target.clone()
            } else if same_origin(&target, &info_origin)
                && target.username().is_empty()
                && target.password().is_none()
                && target.fragment().is_none()
            {
                crate::portal_resume::broker_target(portal_config, target.clone())
                    .map_err(|_| self.record_error("WebVPN 门户目标跳转被拒绝，请稍后重试"))?
            } else {
                return self.fail("WebVPN 门户目标跳转被拒绝，请稍后重试");
            };
        crate::portal_resume::navigate_portal_target(
            self.identity.identity(),
            &self.fingerprint,
            portal_config,
            INFO_TARGET_PREFIX,
            &oauth,
        )
        .await
        .map_err(|reason| {
            tracing::warn!(target:"thukit::auth",event="portal_navigation_failure",service="webvpn",reason);
            let message=format!("{}（{}）",portal_resume_handoff_error_message(reason),reason);
            self.last_error=Some(message.clone());
            message
        })?;
        // Navigation alone is not an authenticated INFO capability. INFO must
        // still prove CSRF and a parsed, account-bound business response.
        self.probe_existing_portal_with_adapter_and_config(user, false, adapter, portal_config)
            .await
    }

    async fn probe_existing_portal(
        &mut self,
        user: &UserIdentity,
        initialize_resource: bool,
    ) -> Result<(), String> {
        let config = self.portal_info_config()?;
        let adapter = InfoSessionAdapter::new(config, self.identity.transport().clone())
            .map_err(|_| String::from("portal_resume_config"))?;
        self.probe_existing_portal_with_adapter(user, initialize_resource, &adapter)
            .await
    }

    async fn probe_existing_portal_with_adapter(
        &mut self,
        user: &UserIdentity,
        initialize_resource: bool,
        adapter: &InfoSessionAdapter,
    ) -> Result<(), String> {
        let portal_config = self.webvpn_identity_config.clone();
        self.probe_existing_portal_with_adapter_and_config(
            user,
            initialize_resource,
            adapter,
            &portal_config,
        )
        .await
    }

    fn portal_info_config(&self) -> Result<InfoWebVpnConfig, String> {
        let portal_config = &self.webvpn_identity_config;
        InfoWebVpnConfig::new(
            portal_config.webvpn_origin().to_string(),
            INFO_TARGET_PREFIX,
        )
        .and_then(|config| config.with_identity_origin(portal_config.identity_origin().to_string()))
        .map_err(|_| String::from("portal_resume_config"))
    }

    async fn probe_existing_portal_with_adapter_and_config(
        &mut self,
        user: &UserIdentity,
        initialize_resource: bool,
        adapter: &InfoSessionAdapter,
        portal_config: &WebVpnIdentityConfig,
    ) -> Result<(), String> {
        let initial = adapter
            .probe_portal_account_with_handoff(user, initialize_resource)
            .await;
        let result = match initial {
            Err(InfoSessionError::PortalResourceContinuation(handoff)) => {
                crate::portal_resume::navigate_handoff(
                    self.identity.identity(),
                    &self.fingerprint,
                    portal_config,
                    INFO_TARGET_PREFIX,
                    &handoff,
                )
                .await
                .map_err(str::to_owned)?;
                // The exact server continuation has now been consumed. Never
                // replay it or return to the resource initializer in this batch.
                match adapter.probe_portal_account_with_handoff(user, false).await {
                    Err(InfoSessionError::MissingCookieCsrf) => {
                        return Err("portal_after_handoff_csrf_missing".to_owned());
                    }
                    Err(InfoSessionError::LoginRequired) => {
                        return Err("portal_after_handoff_login_required".to_owned());
                    }
                    other => other,
                }
            }
            other => other,
        };
        let csrf = result.map_err(|error| {
            // Fixed-stage diagnostics only. Never format the response, URL,
            // account object or network error into the live ledger.
            let reason = match error {
                InfoSessionError::PortalResourceLoginRequired => "portal_resource_login_required",
                InfoSessionError::PortalResourceAuthRequired(stage) => stage.reason(),
                InfoSessionError::PortalResourceStatus { .. } => "portal_resource_http",
                InfoSessionError::PortalResourceUnexpected => "portal_resource_unconfirmed",
                InfoSessionError::MissingCookieCsrf => "portal_resume_csrf_missing",
                InfoSessionError::LoginRequired => "portal_resume_login_required",
                InfoSessionError::CookieBootstrapStatus { .. } => "portal_resume_cookie_http",
                InfoSessionError::CookieBootstrapPath | InfoSessionError::UnexpectedOrigin => {
                    "portal_resume_cookie_route"
                }
                InfoSessionError::PortalAccountStatus { .. } => "portal_resume_account_http",
                InfoSessionError::PortalAccountPath => "portal_resume_account_route",
                InfoSessionError::PortalAccountMismatch => "portal_resume_account_mismatch",
                InfoSessionError::PortalAccountResponse => "portal_resume_account_format",
                InfoSessionError::Transport(_) => "portal_resume_network",
                _ => "portal_resume_unconfirmed",
            };
            tracing::warn!(target: "thukit::auth", event = "portal_probe_failed", service = "webvpn", reason);
            self.last_error = Some(public_error(reason.to_owned()));
            reason.to_owned()
        })?;
        self.portal_csrf = Some(csrf);
        self.portal_bootstrapped = true;
        self.portal_password_required = false;
        // A private credential may have been opened only after this portal
        // handoff reached an explicit login boundary.  Once the resulting
        // account/CSRF proof is complete, that boundary is finished: allow a
        // later, independent portal expiry to inspect the same Rust-owned
        // credential record again.  Do not clear this guard on transport,
        // parser, or business failures; those outcomes remain non-replayable
        // until a fresh explicit retry boundary is opened.
        self.private_credential_attempted = false;
        self.credential_recovery_attempted = false;
        // The restored Cookie snapshot has now crossed a current portal
        // account/CSRF proof boundary.  Only from this point may Identity be
        // used as live authentication by downstream reads.
        self.restored_session = false;
        Ok(())
    }

    fn identity_available_for_portal_probe(&self, user: &UserIdentity) -> bool {
        let snapshot = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        let account_matches = snapshot.user.as_ref() == Some(user);
        let not_expired = snapshot
            .expires_at
            .is_none_or(|expires_at| expires_at > Utc::now());
        (self.service_session_is_proven(ServiceId::Identity)
            || (self.restored_session
                && snapshot.state == ServiceSessionState::Authenticated
                && account_matches
                && not_expired))
            && account_matches
            && not_expired
    }

    fn prepare_explicit_login(&mut self, username: &str, password: &str) -> Result<(), String> {
        if username.trim().is_empty() || password.is_empty() {
            return Err("请输入用户名和密码".to_owned());
        }
        self.live_validation_finished = false;
        self.last_error = None;
        Ok(())
    }

    fn check_recovery_authority(&self) -> Result<(), String> {
        if !self.persist_sessions {
            return Ok(());
        }
        match self.recovery_lease.as_ref() {
            Some(lease) if lease.belongs_to(&self.persistence_root) => {
                match lease.check_current() {
                    Ok(true) => Ok(()),
                    Ok(false) => Err("登录会话已退出或被其他窗口替换，请重新登录".to_owned()),
                    Err(_) => Err("登录恢复权限暂时不可读，已暂停在线请求，请稍后重试".to_owned()),
                }
            }
            // Signed-out constructors have no authority to make network reads.
            None => Err("请先完成统一认证".to_owned()),
            Some(_) => Err("登录恢复权限与当前应用目录不一致，请重新登录".to_owned()),
        }
    }

    fn allow_live_operation(&self) -> Result<(), String> {
        if self.persist_sessions && self.recovery_lease.is_some() {
            self.check_recovery_authority()?;
        }
        if self.live_validation_finished {
            return Err(self
                .last_error
                .clone()
                .unwrap_or_else(|| String::from("后端验证批次已完成，已暂停自动请求")));
        }
        Ok(())
    }

    async fn run_debug_live_validation(&mut self, user: &UserIdentity) -> bool {
        if self.live_validation_finished {
            return false;
        }
        let mut commit_resume = false;
        if let Ok(mut ledger) = crate::live_validation::load() {
            let selection = std::env::var("THYOU_BACKEND_LIVE_CASES").ok();
            if selection
                .as_deref()
                .map_or(Ok(()), |value| ledger.select_cases(value))
                .is_ok()
            {
                let earlier = ledger.clone();
                self.run_debug_live_cases(user, &mut ledger).await;
                commit_resume = ledger.has_new_proof_since(&earlier)
                    && crate::live_validation::save(&ledger).is_ok();
                self.last_error = ledger.failure_summary().map(str::to_owned);
            }
        }
        // This also fails closed when the ledger cannot be loaded or saved.
        // Do not allow Flutter's automatic overview/service establishment to
        // generate an unmeasured second request batch after returning.
        self.live_validation_finished = true;
        commit_resume
    }

    async fn run_debug_live_cases(
        &mut self,
        user: &UserIdentity,
        ledger: &mut crate::live_validation::LiveValidationLedger,
    ) {
        let saved_error = self.last_error.clone();
        if ledger.should_run("identity_session") {
            let result = self
                .service_session_is_proven(ServiceId::Identity)
                .then_some(())
                .ok_or_else(|| String::from("identity session is not authenticated"));
            ledger.record("identity_session", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
        }

        let portal_result = if ledger.should_run("portal_bootstrap") {
            let result = self.ensure_portal_bootstrap(user).await;
            ledger.record("portal_bootstrap", result.clone());
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            result
        } else if self.portal_bootstrapped {
            Ok(())
        } else {
            // Never repeat a passed bootstrap merely to reconstruct proof.
            // Only a persisted navigation checkpoint or this process's
            // completed bootstrap permits dependent session establishment.
            Err(String::from("portal prerequisite became unavailable"))
        };
        if portal_second_factor_requires_batch_pause(
            &portal_result,
            self.service_second_factor.as_ref(),
        ) {
            // The public client completes one target-app roaming challenge at
            // a time. Do not let later independent services request another
            // code and overwrite the pending portal challenge in this batch.
            record_portal_dependent_cases_blocked(ledger);
            let _ = crate::live_validation::save(ledger);
            return;
        }
        let mut learn_course_evidence: Option<LearnValidationEvidence> = None;
        if ledger.should_run("thos_pending") {
            let result = if portal_result.is_err() {
                Err("portal prerequisite became unavailable".to_owned())
            } else {
                self.load_thos_pending(true).await.and_then(|value| {
                    if value.complete && value.source == "live" && value.status == "ready" {
                        Ok(())
                    } else {
                        Err("validation_live_result_required".to_owned())
                    }
                })
            };
            ledger.record("thos_pending", result);
            if crate::live_validation::save(ledger).is_err() {
                return;
            }
        }
        for (case, kind) in [
            ("thos_completed", "completed"),
            ("thos_drafts", "drafts"),
            ("thos_unread", "unread"),
            ("thos_phases", "phases"),
        ] {
            if !ledger.should_run(case) {
                continue;
            }
            let result = if portal_result.is_err() {
                Err("portal prerequisite became unavailable".to_owned())
            } else {
                self.load_thos_task_list(kind.into(), true)
                    .await
                    .and_then(|value| {
                        if value.kind == kind
                            && value.complete
                            && value.source == "live"
                            && value.status == "ready"
                            && value.error.is_none()
                        {
                            Ok(())
                        } else {
                            Err("validation_live_result_required".to_owned())
                        }
                    })
            };
            ledger.record(case, result);
            if crate::live_validation::save(ledger).is_err() {
                return;
            }
        }
        // A selected homework-only retry still needs a new course selector;
        // a historical course pass is not runtime data. Do not repeat a
        // course fetch that already failed earlier in THIS batch.
        let courses_selected_in_batch = ledger.should_run("learn_courses");
        let mut learn_session: Option<Result<(), String>> = None;
        let mut registrar_session: Option<Result<(), String>> = None;
        let mut info_session: Option<Result<(), String>> = None;
        let mut card_session: Option<Result<(), String>> = None;

        if ledger.should_run("learn_courses") {
            let prerequisite = match learn_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Learn) {
                        Ok(())
                    } else {
                        self.establish_service_session("learn".to_owned())
                            .await
                            .map(|_| ())
                    };
                    learn_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                let evidence = self.capture_validation_learn_courses().await?;
                learn_course_evidence = Some(evidence);
                Ok::<(), String>(())
            }
            .await;
            ledger.record("learn_courses", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Learn) {
                learn_session = Some(Err(String::from("learning session became unavailable")));
            }
        }

        if ledger.should_run("learn_calendar") {
            let prerequisite = match learn_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Learn) {
                        Ok(())
                    } else {
                        self.establish_service_session("learn".to_owned())
                            .await
                            .map(|_| ())
                    };
                    learn_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                let calendar = self.load_learn_term_calendar().await?;
                if calendar.source == "live" && calendar.status == "ready" {
                    Ok(())
                } else {
                    Err("validation_live_result_required".to_owned())
                }
            }
            .await;
            ledger.record("learn_calendar", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Learn) {
                learn_session = Some(Err(String::from("learning session became unavailable")));
            }
        }

        if ledger.should_run("school_calendar") {
            let prerequisite = match learn_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Learn) {
                        Ok(())
                    } else {
                        self.establish_service_session("learn".to_owned())
                            .await
                            .map(|_| ())
                    };
                    learn_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                let image = self
                    .load_school_calendar(None, "autumn".into(), "zh".into())
                    .await?;
                if image.source == "live"
                    && image.status == "ready"
                    && image.year == image.latest_year
                    && !image.image_bytes.is_empty()
                {
                    Ok(())
                } else {
                    Err("validation_live_result_required".to_owned())
                }
            }
            .await;
            ledger.record("school_calendar", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Learn) {
                learn_session = Some(Err(String::from("learning session became unavailable")));
            }
        }

        if ledger.should_run("learn_todos") {
            let prerequisite = match learn_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Learn) {
                        Ok(())
                    } else {
                        self.establish_service_session("learn".to_owned())
                            .await
                            .map(|_| ())
                    };
                    learn_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if learn_course_evidence.is_none() && !courses_selected_in_batch {
                    learn_course_evidence = Some(self.capture_validation_learn_courses().await?);
                }
                let evidence = learn_course_evidence
                    .as_ref()
                    .ok_or("course_evidence_unavailable")?;
                self.read_validation_learn_todos(evidence, false)
                    .await
                    .map(|_| ())
            }
            .await;
            ledger.record("learn_todos", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Learn) {
                learn_session = Some(Err(String::from("learning session became unavailable")));
            }
        }

        if ledger.should_run("learn_files") {
            let prerequisite = match learn_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Learn) {
                        Ok(())
                    } else {
                        self.establish_service_session("learn".to_owned())
                            .await
                            .map(|_| ())
                    };
                    learn_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if learn_course_evidence.is_none() && !courses_selected_in_batch {
                    learn_course_evidence = Some(self.capture_validation_learn_courses().await?);
                }
                let course_id = learn_course_evidence
                    .as_ref()
                    .and_then(|evidence| evidence.ids().into_iter().next())
                    .ok_or("prerequisite_unavailable")?;
                let files = self.load_learn_files(course_id).await?;
                if files.source == "live"
                    && files.status == "ready"
                    && files.complete
                    && files.error.is_none()
                {
                    Ok::<(), String>(())
                } else {
                    Err("validation_live_result_required".to_owned())
                }
            }
            .await;
            ledger.record("learn_files", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Learn) {
                learn_session = Some(Err(String::from("learning session became unavailable")));
            }
        }

        if ledger.should_run("learn_discussions") {
            let prerequisite = match learn_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Learn) {
                        Ok(())
                    } else {
                        self.establish_service_session("learn".to_owned())
                            .await
                            .map(|_| ())
                    };
                    learn_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if learn_course_evidence.is_none() && !courses_selected_in_batch {
                    learn_course_evidence = Some(self.capture_validation_learn_courses().await?);
                }
                let course_id = learn_course_evidence
                    .as_ref()
                    .and_then(|evidence| evidence.ids().into_iter().next())
                    .ok_or("prerequisite_unavailable")?;
                let list = self.load_learn_discussions(course_id.clone()).await?;
                if list.course_id == course_id
                    && list.source == "live"
                    && list.status == "ready"
                    && list.complete
                    && list.error.is_none()
                {
                    Ok::<(), String>(())
                } else {
                    Err("validation_live_result_required".to_owned())
                }
            }
            .await;
            ledger.record("learn_discussions", result);
            if crate::live_validation::save(ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Learn) {
                learn_session = Some(Err(String::from("learning session became unavailable")));
            }
        }

        if ledger.should_run("learn_file_download") {
            let prerequisite = match learn_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Learn) {
                        Ok(())
                    } else {
                        self.establish_service_session("learn".to_owned())
                            .await
                            .map(|_| ())
                    };
                    learn_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if learn_course_evidence.is_none() && !courses_selected_in_batch {
                    learn_course_evidence = Some(self.capture_validation_learn_courses().await?);
                }
                let course_id = learn_course_evidence
                    .as_ref()
                    .and_then(|evidence| evidence.ids().into_iter().next())
                    .ok_or("prerequisite_unavailable")?;
                let list = self.load_learn_files(course_id.clone()).await?;
                if list.course_id != course_id
                    || list.source != "live"
                    || list.status != "ready"
                    || !list.complete
                    || list.error.is_some()
                {
                    return Err("validation_live_result_required".to_owned());
                }
                let file = list.files.first().ok_or("prerequisite_unavailable")?;
                let bytes = self
                    .probe_learn_file_download(course_id, file.id.clone())
                    .await?;
                if bytes == 0 {
                    Err("validation_live_result_required".to_owned())
                } else {
                    Ok::<(), String>(())
                }
            }
            .await;
            ledger.record("learn_file_download", result);
            if crate::live_validation::save(ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Learn) {
                learn_session = Some(Err(String::from("learning session became unavailable")));
            }
        }

        let homework_list_selected = ledger.should_run("learn_homework");
        let mut homework_selector = None;
        let mut homework_list_failed = false;
        if homework_list_selected {
            let result = async {
                if portal_result.is_err() {
                    return Err("prerequisite_unavailable".to_owned());
                }
                if learn_course_evidence.is_none() && !courses_selected_in_batch {
                    learn_course_evidence = Some(self.capture_validation_learn_courses().await?);
                }
                let course_id = learn_course_evidence
                    .as_ref()
                    .and_then(|evidence| evidence.ids().into_iter().next())
                    .ok_or("prerequisite_unavailable")?;
                let result = self.load_learn_homework(course_id.clone()).await?;
                validation_scope::require_live_validation_result(&result.source, &result.status)?;
                if result.course_id != course_id {
                    return Err("validation_live_result_required".to_owned());
                }
                homework_selector = result
                    .items
                    .iter()
                    .find(|item| item.detail_available)
                    .map(|item| item.selector.clone());
                Ok::<(), String>(())
            }
            .await;
            homework_list_failed = result.is_err();
            ledger.record("learn_homework", result);
            if crate::live_validation::save(ledger).is_err() {
                return;
            }
        }
        if ledger.should_run("learn_homework_detail") {
            let result = async {
                if portal_result.is_err() || homework_list_failed {
                    return Err("prerequisite_unavailable".to_owned());
                }
                let selector = match homework_selector {
                    Some(selector) => selector,
                    None if homework_list_selected => {
                        return Err("prerequisite_unavailable".to_owned());
                    }
                    None => {
                        if learn_course_evidence.is_none() && !courses_selected_in_batch {
                            learn_course_evidence =
                                Some(self.capture_validation_learn_courses().await?);
                        }
                        let course_id = learn_course_evidence
                            .as_ref()
                            .and_then(|evidence| evidence.ids().into_iter().next())
                            .ok_or("prerequisite_unavailable")?;
                        let list = self.load_learn_homework(course_id).await?;
                        validation_scope::require_live_validation_result(
                            &list.source,
                            &list.status,
                        )?;
                        list.items
                            .iter()
                            .find(|item| item.detail_available)
                            .map(|item| item.selector.clone())
                            .ok_or("prerequisite_unavailable")?
                    }
                };
                let detail = self.load_learn_homework_detail(selector.clone()).await?;
                validation_scope::require_live_validation_result(&detail.source, &detail.status)?;
                if detail.selector != selector {
                    return Err("validation_live_result_required".to_owned());
                }
                Ok::<(), String>(())
            }
            .await;
            ledger.record("learn_homework_detail", result);
            if crate::live_validation::save(ledger).is_err() {
                return;
            }
        }

        if ledger.should_run("info_news") {
            let was_proven = self.service_session_is_proven(ServiceId::Info);
            let prerequisite = match info_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Info) {
                        Ok(())
                    } else {
                        self.establish_service_session("info".to_owned())
                            .await
                            .map(|_| ())
                    };
                    info_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if !was_proven {
                    // INFO establishment already parsed a real news page.
                    return Ok(());
                }
                self.load_info_news(1, 10, None, None).await.map(|_| ())
            }
            .await;
            ledger.record("info_news", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Info) {
                info_session = Some(Err(String::from("info session became unavailable")));
            }
        }

        let mut subscription_selector = None;
        let mut subscription_list_failed = false;
        for case in ["info_subscriptions", "info_favorites"] {
            if !ledger.should_run(case) {
                continue;
            }
            let prerequisite = match info_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Info) {
                        Ok(())
                    } else {
                        self.establish_service_session("info".to_owned())
                            .await
                            .map(|_| ())
                    };
                    info_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if case == "info_subscriptions" {
                    let result = self.load_info_news_subscriptions().await?;
                    validation_scope::require_live_validation_result(
                        &result.source,
                        &result.status,
                    )?;
                    subscription_selector = result.rules.first().map(|rule| rule.selector.clone());
                    Ok(())
                } else {
                    let result = self.load_info_news_favorites().await?;
                    validation_scope::require_live_validation_result(
                        &result.source,
                        &result.status,
                    )?;
                    if result.empty != result.items.is_empty() {
                        return Err("validation_live_result_required".to_owned());
                    }
                    Ok(())
                }
            }
            .await;
            if case == "info_subscriptions" && result.is_err() {
                subscription_list_failed = true;
            }
            ledger.record(case, result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Info) {
                info_session = Some(Err(String::from("info session became unavailable")));
            }
        }

        if ledger.should_run("info_subscription_feed") {
            let prerequisite = match info_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Info) {
                        Ok(())
                    } else {
                        self.establish_service_session("info".to_owned())
                            .await
                            .map(|_| ())
                    };
                    info_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if subscription_list_failed {
                    return Err("prerequisite_unavailable".to_owned());
                }
                let selector = match subscription_selector {
                    Some(selector) => selector,
                    None => {
                        let rules = self.load_info_news_subscriptions().await?;
                        validation_scope::require_live_validation_result(
                            &rules.source,
                            &rules.status,
                        )?;
                        rules
                            .rules
                            .first()
                            .map(|rule| rule.selector.clone())
                            .ok_or_else(|| "prerequisite_unavailable".to_owned())?
                    }
                };
                let result = self.load_info_news_subscription_page(selector, 1).await?;
                validation_scope::require_live_validation_result(
                    result.source.as_deref().unwrap_or(""),
                    result.status.as_deref().unwrap_or(""),
                )?;
                if result.feed != "subscription" {
                    return Err("validation_live_result_required".to_owned());
                }
                Ok(())
            }
            .await;
            ledger.record("info_subscription_feed", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
        }

        if ledger.should_run("registrar_schedule") {
            let was_proven = self.service_session_is_proven(ServiceId::Registrar);
            let prerequisite = match registrar_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Registrar) {
                        Ok(())
                    } else if learn_session.as_ref().is_some_and(Result::is_err) {
                        Err(String::from("learning prerequisite became unavailable"))
                    } else {
                        self.establish_service_session("registrar".to_owned())
                            .await
                            .map(|_| ())
                    };
                    registrar_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                if !was_proven {
                    // Establishment just parsed the real calendar response.
                    return Ok(());
                }
                let source = self
                    .grades_source
                    .clone()
                    .ok_or_else(|| String::from("registrar source is not available"))?;
                let range = validation_campus_date_range(campus_date_at(Utc::now()))?;
                source
                    .list_schedule(range)
                    .await
                    .map(|_| ())
                    .map_err(|error| {
                        self.record_error(format!("registrar schedule validation: {error}"))
                    })
            }
            .await;
            ledger.record("registrar_schedule", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Registrar) {
                registrar_session = Some(Err(String::from("registrar session became unavailable")));
            }
        }

        if ledger.should_run("registrar_grades") {
            let prerequisite = match registrar_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Registrar) {
                        Ok(())
                    } else if learn_session.as_ref().is_some_and(Result::is_err) {
                        Err(String::from("learning prerequisite became unavailable"))
                    } else {
                        self.establish_service_session("registrar".to_owned())
                            .await
                            .map(|_| ())
                    };
                    registrar_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                self.load_grades().await.map(|_| ())
            }
            .await;
            ledger.record("registrar_grades", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Registrar) {
                registrar_session = Some(Err(String::from("registrar session became unavailable")));
            }
        }

        if ledger.should_run("registrar_exams") {
            let prerequisite = match registrar_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Registrar) {
                        Ok(())
                    } else if learn_session.as_ref().is_some_and(Result::is_err) {
                        Err(String::from("learning prerequisite became unavailable"))
                    } else {
                        self.establish_service_session("registrar".to_owned())
                            .await
                            .map(|_| ())
                    };
                    registrar_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                self.load_exams(String::new(), String::new())
                    .await
                    .and_then(|report| {
                        validation_scope::require_live_validation_result(
                            report.source.as_deref().unwrap_or(""),
                            report.status.as_deref().unwrap_or(""),
                        )
                    })
            }
            .await;
            ledger.record("registrar_exams", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::Registrar) {
                registrar_session = Some(Err(String::from("registrar session became unavailable")));
            }
        }

        if ledger.should_run("campus_card_account") {
            let prerequisite = match card_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if self.service_session_is_proven(ServiceId::CampusCard) {
                        Ok(())
                    } else {
                        self.establish_service_session("campus_card".to_owned())
                            .await
                            .map(|_| ())
                    };
                    card_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                self.load_campus_card_account().await.map(|_| ())
            }
            .await;
            ledger.record("campus_card_account", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
            if !self.service_session_is_proven(ServiceId::CampusCard) {
                card_session = Some(Err(String::from("campus card session became unavailable")));
            }
        }

        if ledger.should_run("campus_card_transactions") {
            let prerequisite = match card_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if self.service_session_is_proven(ServiceId::CampusCard) {
                        Ok(())
                    } else {
                        self.establish_service_session("campus_card".to_owned())
                            .await
                            .map(|_| ())
                    };
                    card_session = Some(result.clone());
                    result
                }
            };
            let result = async {
                prerequisite?;
                let end = campus_date_at(Utc::now());
                let start = end - chrono::Duration::days(7);
                self.load_campus_card_transactions(start.to_string(), end.to_string())
                    .await
                    .map(|_| ())
            }
            .await;
            ledger.record("campus_card_transactions", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
        }

        if ledger.should_run("library_area_tree") {
            // Library establishment itself verifies a real parsed area tree;
            // do not immediately repeat the same successful read.
            let info_prerequisite = match info_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Info) {
                        Ok(())
                    } else {
                        self.establish_service_session("info".to_owned())
                            .await
                            .map(|_| ())
                    };
                    info_session = Some(result.clone());
                    result
                }
            };
            let result = match info_prerequisite {
                Ok(()) => self
                    .establish_service_session("library".to_owned())
                    .await
                    .map(|_| ()),
                Err(error) => Err(error),
            };
            ledger.record("library_area_tree", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
        }

        if ledger.should_run("classroom_buildings") {
            // Classroom establishment reads and retains the real building list.
            let info_prerequisite = match info_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Info) {
                        Ok(())
                    } else {
                        self.establish_service_session("info".to_owned())
                            .await
                            .map(|_| ())
                    };
                    info_session = Some(result.clone());
                    result
                }
            };
            let result = match info_prerequisite {
                Ok(()) => self
                    .establish_service_session("classroom".to_owned())
                    .await
                    .map(|_| ()),
                Err(error) => Err(error),
            };
            ledger.record("classroom_buildings", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
        }

        if ledger.should_run("electricity_remainder") {
            // Electricity establishment proves the business page by parsing
            // one remainder response, so a second immediate read is redundant.
            let info_prerequisite = match info_session.as_ref() {
                Some(result) => result.clone(),
                None => {
                    let result = if portal_result.is_err() {
                        Err(String::from("portal prerequisite became unavailable"))
                    } else if self.service_session_is_proven(ServiceId::Info) {
                        Ok(())
                    } else {
                        self.establish_service_session("info".to_owned())
                            .await
                            .map(|_| ())
                    };
                    info_session = Some(result.clone());
                    result
                }
            };
            let result = match info_prerequisite {
                Ok(()) => self
                    .establish_service_session("electricity".to_owned())
                    .await
                    .map(|_| ()),
                Err(error) => Err(error),
            };
            ledger.record("electricity_remainder", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
        }

        // The overview itself would repeat the already-tested course, todo and
        // calendar reads. Treat its remote prerequisites as proven only when
        // all three independent live sections passed; aggregation/mapping has
        // dedicated local regressions.
        if ledger.should_run("overview_live_inputs") {
            let all_sections_passed = ["learn_courses", "learn_todos", "registrar_schedule"]
                .iter()
                .all(|name| {
                    ledger
                        .cases
                        .get(*name)
                        .is_some_and(|case| case.status == "passed")
                });
            let result = all_sections_passed
                .then_some(())
                .ok_or_else(|| String::from("overview live inputs are incomplete"));
            ledger.record("overview_live_inputs", result);
            if crate::live_validation::save(&ledger).is_err() {
                return;
            }
        }

        self.last_error = saved_error;
    }

    async fn ensure_info_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        crate::telemetry::timing::phase(crate::telemetry::timing::Phase::ServiceHandoff, async {
            let transport = self.identity.transport().clone();
            // Keep a previously constructed, validated deployment config when a
            // reader is rebuilding an expired adapter. When there is no adapter
            // yet, derive the INFO config from the same WebVPN identity profile
            // used by portal recovery; silently switching to a second hard-coded
            // origin would split the Cookie/handoff boundary.
            let existing_config = self
                .info_adapter
                .as_ref()
                .map(|adapter| adapter.config().clone());

            if self.service_session_is_proven(ServiceId::Info) {
                return Ok(());
            }
            if self.info_adapter.is_some()
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Info)
                    .state
                    != ServiceSessionState::Anonymous
            {
                self.invalidate_service_session(ServiceId::Info);
            }

            {
                let config = match existing_config {
                    Some(config) => config,
                    None => self
                        .portal_info_config()
                        .map_err(|error| self.record_error(format!("INFO config: {error}")))?,
                };
                let info = InfoSessionAdapter::new(config, transport.clone())
                    .map_err(|error| self.record_error(format!("INFO adapter: {error}")))?;
                let result = match info
                    .establish_portal(&mut self.coordinator, user.clone(), self.portal_csrf.take())
                    .await
                {
                    Ok(result) => result,
                    Err(error) => {
                        self.invalidate_service_session(ServiceId::Info);
                        return Err(self.record_error(format!("INFO session: {error}")));
                    }
                };
                self.info_roaming_url = Some(result.roaming_url);
                self.info_adapter = Some(info);
            }

            if self.service_session_is_proven(ServiceId::Info) {
                Ok(())
            } else {
                self.invalidate_service_session(ServiceId::Info);
                Err(self.record_error("INFO 服务会话建立状态未确认"))
            }
        })
        .await
    }

    /// Reader-side INFO establishment includes the shared WebVPN portal
    /// prerequisite. Explicit service actions already perform this sequence,
    /// but cache-first readers can be the first operation after a process
    /// restart and must not assume that a persisted Identity snapshot still
    /// carries a usable portal CSRF/session proof.
    async fn ensure_info_reader_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.service_session_is_proven(ServiceId::Info) {
            return Ok(());
        }
        let state = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .state;
        if state != ServiceSessionState::Anonymous
            || self.service_recovery_context_exists(ServiceId::Info)
        {
            // A prior INFO proof may have expired or its bounded refresh may
            // already have been consumed. Reuse that one-shot gate rather than
            // opening another recovery handoff from a reader.
            return self
                .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await;
        }
        // An explicitly absent INFO session is a fresh lazy setup, not an
        // expiry, but its portal proof still needs the same bounded retry
        // bookkeeping as later refreshes. This prevents a transient bootstrap
        // failure from being replayed by every cache-first reader.
        let witness = self.identity.transport().replay_fence();
        let result = async {
            self.ensure_portal_bootstrap(user).await?;
            self.ensure_info_session(user).await
        }
        .await;
        self.record_recovery_result(ServiceId::Info, &result, witness);
        result
    }

    fn info_session_context_exists(&self) -> bool {
        self.info_adapter.is_some()
            || self.info_roaming_url.is_some()
            || self.service_recovery_context_exists(ServiceId::Info)
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Info)
                .state
                != ServiceSessionState::Anonymous
    }

    /// A seat/socket read is live-only. It may recover a library session that
    /// was previously established and then explicitly expired, but an
    /// ordinary first read must not fan out into a new library handoff.
    async fn ensure_library_reader_session(&mut self) -> Result<(), String> {
        if self.service_session_is_proven(ServiceId::Library) {
            return Ok(());
        }
        let context_exists = self.library_adapter.is_some()
            || self.service_recovery_context_exists(ServiceId::Library)
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Library)
                .state
                != ServiceSessionState::Anonymous;
        if !context_exists {
            return self.fail("图书馆服务会话未建立");
        }
        self.invalidate_service_session(ServiceId::Library);
        self.refresh_nonacademic_service_after_expiry(ServiceId::Library)
            .await
            .map_err(|error| self.record_error(format!("图书馆服务自动续接失败: {error}")))?;
        if !self.service_session_is_proven(ServiceId::Library) {
            return self.fail("图书馆服务自动续接后会话未确认");
        }
        Ok(())
    }

    /// Classroom, electricity and the physical-education report use the
    /// INFO/WebVPN proof as their shared parent. If a child (or that parent)
    /// was already present but is no
    /// longer proven, refresh INFO through the bounded gate before rebuilding
    /// the child. A first-ever child read still uses the normal lazy setup.
    async fn ensure_classroom_reader_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.classroom_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.classroom_adapter.is_some()
            || self.classroom_buildings.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.ensure_classroom_session(user).await
    }

    async fn ensure_electricity_reader_session(
        &mut self,
        user: &UserIdentity,
    ) -> Result<(), String> {
        if self.electricity_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.electricity_adapter.is_some()
            || self.electricity_proof.is_some()
            || self.electricity_remainder_prefetch.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.ensure_electricity_session(user).await
    }

    async fn ensure_physical_exam_reader_session(
        &mut self,
        user: &UserIdentity,
    ) -> Result<(), String> {
        if self.physical_exam_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.physical_exam_adapter.is_some()
            || self.physical_exam_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_physical_exam_adapter(user).await
    }

    /// Prepares the degree-program adapter inside the already-confirmed INFO
    /// session.  It deliberately performs no business read: the read that
    /// follows owns its own expiry classification, and the INFO session alone
    /// is enough to take the registrar handoff.
    async fn ensure_program_reader_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.program_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.program_adapter.is_some()
            || self.program_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_program_adapter(user).await
    }

    async fn roam_default_after_read_failure(
        &self,
        selector: &'static str,
    ) -> Result<(), &'static str> {
        let Some(info) = self.info_adapter.as_ref() else {
            return Err("info_session_expired");
        };
        if info.additional_roaming(selector).await.is_ok() {
            return Ok(());
        }
        // `thu-info-lib` retries a failed default roam once before it retries
        // the original read. This is a GET-only INFO navigation bootstrap; it
        // does not submit credentials or repeat the target business request.
        info.additional_roaming(selector)
            .await
            .map(|_| ())
            .map_err(|error| info_failure_code(&error))
    }

    async fn prepare_program_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        self.invalidate_program_session();
        self.ensure_info_session(user).await?;
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(user)
        {
            return self.fail("培养方案服务会话用户不匹配");
        }
        if !self.service_session_is_proven(ServiceId::Info) {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }

        // Match the reference's operation-first default wrapper: the ordinary
        // request uses this fixed mapping first, and any read error may trigger
        // one allowlisted INFO roam and one retry.  Do not duplicate the
        // reference wrapper's separate identity re-login path here; a failed
        // handoff remains a failure.  The INFO session above authenticates the
        // mapping, and the adapter retains its expiry classification.
        // The mapping path is this constant's, but the origin must stay the
        // INFO session's own WebVPN origin: a second, hard-coded origin would
        // split the Cookie and handoff boundary that `ensure_info_session`
        // deliberately keeps single.
        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(REGISTRAR_WEBVPN_BASE_URL).expect("static program mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter =
            ProgramAdapter::try_with_transport(base_url, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("program adapter: {error}")))?;
        self.program_adapter = Some(adapter);
        Ok(())
    }

    /// Reads the degree-program completion report.
    ///
    /// The report is a grade-like document, so it is read live every time and
    /// never served from a cached copy: a report from earlier in this process
    /// has no value the caller could not get from the live service, and
    /// presenting it as current would be worse than reporting the failure.
    pub async fn load_program_completion_result(
        &mut self,
    ) -> Result<ProgramCompletionResultDto, String> {
        crate::telemetry::observe("program", "load_program_completion_result", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.apply_reference_academic_stage(&user);
            let is_graduate = self.stage == AcademicStage::Graduate;
            let roam_target = if is_graduate {
                crate::program_read::GRADUATE_PROGRAM_WEBVPN_TARGET
            } else {
                crate::program_read::PROGRAM_WEBVPN_TARGET
            };
            self.ensure_program_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.program_adapter.as_ref() else {
                    return self.fail("培养方案服务会话未建立");
                };
                if is_graduate {
                    adapter.read_graduate_completion_with_proof().await
                } else {
                    adapter.read_completion_with_proof().await
                }
            };
            if result.is_err() {
                let first_read_expired =
                    matches!(&result, Err(error) if error.is_session_expired());
                if let Err(reason) = self.roam_default_after_read_failure(roam_target).await {
                    if first_read_expired {
                        self.invalidate_program_session();
                    }
                    return Err(self.record_business_failure("program", "program_roam", reason));
                }
                let Some(adapter) = self.program_adapter.as_ref() else {
                    return self.fail("培养方案服务会话未建立");
                };
                result = if is_graduate {
                    adapter.read_graduate_completion_with_proof().await
                } else {
                    adapter.read_completion_with_proof().await
                };
            }
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_program_session();
            }
            match result {
                Ok(read) => {
                    self.program_proof = Some(read.proof);
                    if !self.program_service_is_proven() {
                        return self.fail("培养方案服务会话证明未确认，请重新建立服务会话");
                    }
                    self.last_error = None;
                    self.persist_resume_state_after_live_read(&user, "program_completion");
                    Ok(ProgramCompletionResultDto {
                        report: read.value,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => Err(self.record_business_failure(
                    "program",
                    "program_read",
                    error.diagnostic_code(),
                )),
            }
        })
        .await
    }

    /// Prepares the teaching-evaluation adapter inside the already-confirmed
    /// INFO session.  Like the program reader it performs no business read:
    /// the list request that follows owns its own expiry classification.
    async fn ensure_assessment_reader_session(
        &mut self,
        user: &UserIdentity,
    ) -> Result<(), String> {
        if self.assessment_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.assessment_adapter.is_some()
            || self.assessment_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_assessment_adapter(user).await
    }

    async fn prepare_assessment_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        self.invalidate_assessment_session();
        self.ensure_info_session(user).await?;
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(user)
        {
            return self.fail("教学评估服务会话用户不匹配");
        }
        if !self.service_session_is_proven(ServiceId::Info) {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }

        // Match the reference's operation-first default wrapper: the ordinary
        // list request uses this fixed mapping first, and any read error may
        // trigger one allowlisted INFO roam and one retry.  Do not duplicate
        // the reference wrapper's separate identity re-login path; a failed
        // handoff remains a failure.  The INFO session above authenticates the
        // mapping, and the adapter retains its expiry classification.
        // The mapping path is this constant's, but the origin must stay the
        // INFO session's own WebVPN origin: a second, hard-coded origin would
        // split the Cookie and handoff boundary that `ensure_info_session`
        // deliberately keeps single.
        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(ASSESSMENT_WEBVPN_BASE_URL).expect("static assessment mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter =
            AssessmentAdapter::try_with_transport(base_url, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("assessment adapter: {error}")))?;
        self.assessment_adapter = Some(adapter);
        Ok(())
    }

    /// Reads the teaching-evaluation questionnaire list.
    ///
    /// The list is read live every time and never served from a cached copy:
    /// the page only exists while the questionnaire window is open, so a
    /// retained list would present a closed window as outstanding work.  The
    /// service's explicit closed-window answer is reported as that state, and
    /// an empty list is reported as a failure rather than as "nothing to do".
    pub async fn load_assessment_list_result(&mut self) -> Result<AssessmentListResultDto, String> {
        crate::telemetry::observe("assessment", "load_assessment_list_result", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_assessment_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.assessment_adapter.as_ref() else {
                    return self.fail("教学评估服务会话未建立");
                };
                adapter.read_list_with_proof().await
            };
            if result.is_err() {
                let first_read_expired =
                    matches!(&result, Err(error) if error.is_session_expired());
                if let Err(reason) = self
                    .roam_default_after_read_failure(
                        crate::assessment_read::ASSESSMENT_WEBVPN_TARGET,
                    )
                    .await
                {
                    if first_read_expired {
                        self.invalidate_assessment_session();
                    }
                    self.last_assessment_failure_code = Some(reason);
                    return Err(self.record_business_failure(
                        "assessment",
                        "assessment_roam",
                        reason,
                    ));
                }
                let Some(adapter) = self.assessment_adapter.as_ref() else {
                    return self.fail("教学评估服务会话未建立");
                };
                result = adapter.read_list_with_proof().await;
            }
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_assessment_session();
            }
            match result {
                Ok(read) => {
                    self.assessment_proof = Some(read.proof);
                    if !self.assessment_service_is_proven() {
                        return self.fail("教学评估服务会话证明未确认，请重新建立服务会话");
                    }
                    self.last_error = None;
                    self.last_assessment_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "assessment_list");
                    let items = read
                        .value
                        .items
                        .into_iter()
                        .map(|item| AssessmentListItemDto {
                            name: item.name,
                            evaluated: item.evaluated,
                            reference: item.reference,
                        })
                        .collect();
                    Ok(AssessmentListResultDto {
                        items,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_assessment_failure_code = Some(reason);
                    Err(self.record_business_failure("assessment", "assessment_list", reason))
                }
            }
        })
        .await
    }

    /// Reads the questionnaire form one list row named, so a caller can show
    /// its questions and fill in answers.
    /// The row is addressed through the opaque reference the list handed out,
    /// which the adapter resolves against its own retained route table: a
    /// caller never names a service path.  The form that comes back is held by
    /// this runtime until it is submitted or a newer read replaces it, and the
    /// service's submission state stays inside it.
    pub async fn load_assessment_form_result(
        &mut self,
        reference: &AssessmentRef,
    ) -> Result<AssessmentFormViewDto, String> {
        crate::telemetry::observe("assessment", "load_assessment_form_result", async {
            self.allow_live_operation()?;
            self.ensure_identity_user_for_live_read().await?;
            if !self.assessment_service_is_proven() {
                return self.fail("教学评估服务会话未建立，请先刷新教学评估列表");
            }
            let Some(adapter) = self.assessment_adapter.as_ref() else {
                return self.fail("教学评估服务会话未建立，请先刷新教学评估列表");
            };
            let mut result = adapter.read_form(reference).await;
            let local_route_failure = result.as_ref().err().is_some_and(|error| {
                matches!(
                    error.diagnostic_code(),
                    "assessment_form_stale" | "assessment_form_foreign" | "assessment_form_unknown"
                )
            });
            if result.is_err() && !local_route_failure {
                let first_read_expired =
                    matches!(&result, Err(error) if error.is_session_expired());
                if let Err(reason) = self
                    .roam_default_after_read_failure(
                        crate::assessment_read::ASSESSMENT_WEBVPN_TARGET,
                    )
                    .await
                {
                    if first_read_expired {
                        self.invalidate_assessment_session();
                    }
                    self.last_assessment_failure_code = Some(reason);
                    return Err(self.record_business_failure(
                        "assessment",
                        "assessment_form_roam",
                        reason,
                    ));
                }
                let Some(adapter) = self.assessment_adapter.as_ref() else {
                    return self.fail("教学评估服务会话未建立");
                };
                result = adapter.read_form(reference).await;
            }
            match result {
                Ok(evaluation) => {
                    // A form is retained with the list generation it was read
                    // from, so a later list read makes this one unusable rather
                    // than posting answers against a superseded questionnaire.
                    let view = evaluation.view();
                    let field_count = evaluation.form().field_count();
                    self.pending_assessment_form = Some(evaluation);
                    self.last_error = None;
                    self.last_assessment_failure_code = None;
                    Ok(form_view_dto(&view, field_count))
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_assessment_failure_code = Some(reason);
                    if error.is_session_expired()
                        || matches!(
                            reason,
                            "assessment_form_stale"
                                | "assessment_form_foreign"
                                | "assessment_form_unknown"
                        )
                    {
                        self.invalidate_assessment_session();
                    }
                    Err(self.record_business_failure("assessment", "assessment_form", reason))
                }
            }
        })
        .await
    }

    /// Stores one filled-in questionnaire.
    ///
    /// The answers are applied to the form this runtime read, so the body that
    /// leaves is the service's own page with the caller's scores and comments
    /// filled in; there is no path by which a caller can supply a body, a
    /// route, or the transaction state a submission carries.
    ///
    /// This is a one-shot write.  It is dispatched exactly once: if the
    /// service did not answer with its own success result, the outcome is
    /// reported as unconfirmed and is never replayed.  A submission for a row
    /// already dispatched from this session is refused until a fresh list read
    /// replaces the generation.
    pub async fn submit_assessment_form(
        &mut self,
        answers: &AssessmentAnswers,
    ) -> Result<CampusRuntimeStatusDto, String> {
        crate::telemetry::observe("assessment", "submit_assessment_form", async {
            self.allow_live_operation()?;
            self.ensure_identity_user_for_live_read().await?;
            if !self.assessment_service_is_proven() {
                return self.fail("教学评估服务会话未建立，请先刷新教学评估列表");
            }
            let Some(mut evaluation) = self.pending_assessment_form.take() else {
                return self.fail("请先打开该课程的教学评估问卷");
            };
            if evaluation.reference() != answers.reference() {
                return self.fail("评估问卷与提交内容不一致，请重新打开问卷");
            }
            if let Err(error) = answers.apply_to(evaluation.form_mut()) {
                // The answers never reached the client, so the form is put back
                // rather than consumed: a caller that mis-sizes an answer set
                // can correct it without re-reading the questionnaire.
                self.pending_assessment_form = Some(evaluation);
                let reason = AssessmentAdapterError::Input(error).diagnostic_code();
                self.last_assessment_failure_code = Some(reason);
                return Err(self.record_business_failure(
                    "assessment",
                    "assessment_answers",
                    reason,
                ));
            }
            let Some(adapter) = self.assessment_adapter.as_ref() else {
                return self.fail("教学评估服务会话未建立，请先刷新教学评估列表");
            };
            match adapter.submit_form(&evaluation).await {
                Ok(()) => {
                    self.last_assessment_failure_code = None;
                    self.last_error = None;
                    Ok(self.status())
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_assessment_failure_code = Some(reason);
                    // A dispatched submission is never retried here or
                    // anywhere above: the adapter has already refused a second
                    // dispatch of this row, so the only safe next step is a
                    // fresh list read, which is what the reported state tells
                    // the user to do.  `error.is_unconfirmed()` is the case
                    // where the service may already hold the answers.
                    self.invalidate_assessment_session();
                    Err(self.record_business_failure("assessment", "assessment_submit", reason))
                }
            }
        })
        .await
    }

    /// Prepares the e-invoice adapter inside the already-confirmed INFO
    /// session.  Like the other INFO-hosted readers it performs no business
    /// read here: the list request that follows owns its own expiry
    /// classification.  The handoff itself is a two-hop ticket exchange that
    /// stays inside the invoice module, so this layer never sees a ticket.
    async fn ensure_invoice_reader_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.invoice_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.invoice_adapter.is_some()
            || self.invoice_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_invoice_adapter(user).await
    }

    async fn prepare_invoice_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        self.invalidate_invoice_session();
        self.ensure_info_session(user).await?;
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(user)
        {
            return self.fail("发票服务会话用户不匹配");
        }
        if !self.service_session_is_proven(ServiceId::Info) {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }

        // A proven INFO session does not by itself establish the invoice
        // application's legacy session.  Follow the reference's app-specific
        // roaming route before reading the list; the selector allowlist pins
        // its host and mapping, and the invoice module owns the one-time ticket
        // exchange.  Do not expose a handoff URL or ticket if this fails.
        let handoff = match self.info_adapter.as_ref() {
            Some(info) => info.additional_roaming(INVOICE_WEBVPN_TARGET).await,
            None => return Err(self.record_error("INFO 服务会话尚未建立")),
        };
        if handoff.is_err() {
            self.last_invoice_failure_code = Some("invoice_handoff");
            return Err(self.record_error("发票服务交接失败"));
        }

        // The mapping path is fixed by this module, but the origin must stay
        // the INFO session's own WebVPN origin so Cookie and handoff traffic
        // share the same CampusHttpTransport boundary.
        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(INVOICE_WEBVPN_BASE_URL).expect("static invoice mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter =
            InvoiceAdapter::try_with_transport(base_url, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("invoice adapter: {error}")))?;
        self.invoice_adapter = Some(adapter);
        Ok(())
    }

    /// Reads one page of e-invoice records.
    ///
    /// The page is read live every time and never served from a cached copy: a
    /// retained page would present a superseded reimbursement state as the
    /// current one.  The caller's page number is bounded before session work,
    /// and the service's document identifier for each row stays inside Rust.
    pub async fn load_invoice_list_result(
        &mut self,
        page: u32,
    ) -> Result<InvoiceListResultDto, String> {
        crate::telemetry::observe("invoice", "load_invoice_list_result", async {
            self.allow_live_operation()?;
            if page == 0 || page > MAX_INVOICE_PAGE {
                self.last_invoice_failure_code = Some("invoice_config");
                return Err(self.record_business_failure(
                    "invoice",
                    "invoice_list",
                    "invoice_config",
                ));
            }
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_invoice_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.invoice_adapter.as_ref() else {
                    return self.fail("发票服务会话未建立");
                };
                adapter.read_list_with_proof(page).await
            };
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_invoice_session();
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    return Err(self.record_error(format!("发票自动续接失败: {error}")));
                }
                let user = self.ensure_identity_user_for_live_read().await?;
                self.prepare_invoice_adapter(&user).await?;
                let Some(adapter) = self.invoice_adapter.as_ref() else {
                    return self.fail("发票自动续接后会话未建立");
                };
                result = adapter.read_list_with_proof(page).await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_invoice_session();
                    return self.fail("发票自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(read) => {
                    self.invoice_proof = Some(read.proof);
                    if !self.invoice_service_is_proven() {
                        return self.fail("发票服务会话证明未确认，请重新建立服务会话");
                    }
                    self.last_error = None;
                    self.last_invoice_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "invoice_list");
                    let records = read
                        .value
                        .records
                        .into_iter()
                        .map(|record| InvoiceListItemDto {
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
                    Ok(InvoiceListResultDto {
                        records,
                        total: read.value.total,
                        page,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_invoice_failure_code = Some(reason);
                    Err(self.record_business_failure("invoice", "invoice_list", reason))
                }
            }
        })
        .await
    }

    /// Reads one invoice document, addressed by a reference this runtime's
    /// current list read produced.
    ///
    /// The response is a bounded binary read, so an answer that is not the
    /// service's own PDF is reported as a deployment failure rather than
    /// returned as a document.  A reference from a superseded list does not
    /// resolve: the adapter that produced it has already been replaced.
    pub async fn load_invoice_document_result(
        &mut self,
        reference: &crate::invoice_read::InvoiceRef,
    ) -> Result<InvoiceDocumentResultDto, String> {
        crate::telemetry::observe("invoice", "load_invoice_document_result", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_invoice_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.invoice_adapter.as_ref() else {
                    return self.fail("发票服务会话未建立");
                };
                adapter.read_document_with_proof(reference).await
            };
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_invoice_session();
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    return Err(self.record_error(format!("发票自动续接失败: {error}")));
                }
                let user = self.ensure_identity_user_for_live_read().await?;
                self.prepare_invoice_adapter(&user).await?;
                let Some(adapter) = self.invoice_adapter.as_ref() else {
                    return self.fail("发票自动续接后会话未建立");
                };
                result = adapter.read_document_with_proof(reference).await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_invoice_session();
                    return self.fail("发票自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(read) => {
                    self.invoice_proof = Some(read.proof);
                    if !self.invoice_service_is_proven() {
                        return self.fail("发票服务会话证明未确认，请重新建立服务会话");
                    }
                    self.last_error = None;
                    self.last_invoice_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "invoice_document");
                    Ok(InvoiceDocumentResultDto {
                        bytes: read.value.bytes,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_invoice_failure_code = Some(reason);
                    Err(self.record_business_failure("invoice", "invoice_document", reason))
                }
            }
        })
        .await
    }

    /// Prepares one payroll ledger's adapter inside the already-confirmed INFO
    /// session.  The two ledgers are two path families on one host and one
    /// mapping, so each needs its own adapter instance: the ledger a proof was
    /// issued for is part of that proof, and a receipt from the other ledger
    /// must not be presented as this one's.
    async fn ensure_bank_payment_reader_session(
        &mut self,
        user: &UserIdentity,
        ledger: BankLedger,
    ) -> Result<(), String> {
        if self
            .bank_payment_adapter
            .as_ref()
            .map(BankPaymentAdapter::ledger)
            == Some(ledger)
            && self.bank_payment_service_is_proven()
        {
            return Ok(());
        }
        let context_exists = self.bank_payment_adapter.is_some()
            || self.bank_payment_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_bank_payment_adapter(user, ledger).await
    }

    async fn prepare_bank_payment_adapter(
        &mut self,
        user: &UserIdentity,
        ledger: BankLedger,
    ) -> Result<(), String> {
        self.invalidate_bank_payment_session();
        self.ensure_info_session(user).await?;

        // The payroll ledger is addressed at its own fixed WebVPN mapping.  The
        // reference client reaches this host through its `"default"` roam, and
        // that roam's *last* action is `return await uFetch(url)` — a plain GET
        // of this very mapping's `/yhdfcx/search.do` page, whose `<option>`
        // values are the years.  The portal leg before it only discovers the
        // mapped URL, which this engine already holds as a constant, and this
        // engine's own `read_years` performs exactly that GET.  Dispatching the
        // portal leg as well therefore adds a request the reference does not
        // require the caller to depend on, and one the portal answers for this
        // selector with a login requirement.  The INFO session above stays the
        // precondition and is what authenticates the mapping, and the adapter
        // keeps its own expiry classification for a mapping that has since
        // lapsed.
        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let expected = Url::parse(BANK_WEBVPN_BASE_URL).expect("static bank mapping");
        base_url.set_path(expected.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter = BankPaymentAdapter::try_with_transport(
            base_url,
            ledger,
            self.identity.transport().clone(),
        )
        .map_err(|error| self.record_error(format!("银行到款 adapter: {error}")))?;
        self.bank_payment_adapter = Some(adapter);
        Ok(())
    }

    /// Reads one payroll ledger: the years the service offers, then every
    /// receipt those years hold.
    ///
    /// The ledger is read live every time and never served from a cached copy:
    /// a retained statement would present a superseded disbursement as the
    /// current one.  The year batches are dispatched sequentially through the
    /// shared transport, so one call stays inside the request gate's bounded
    /// read dispatch.
    pub async fn load_bank_payment_ledger_result(
        &mut self,
        ledger: BankLedger,
    ) -> Result<BankPaymentLedgerResultDto, String> {
        crate::telemetry::observe("bank_payment", "load_bank_payment_ledger_result", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_bank_payment_reader_session(&user, ledger)
                .await?;

            let mut result = {
                let Some(adapter) = self.bank_payment_adapter.as_ref() else {
                    return self.fail("银行到款服务会话未建立");
                };
                adapter.read_ledger_with_proof().await
            };
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_bank_payment_session();
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    return Err(self.record_error(format!("银行到款自动续接失败: {error}")));
                }
                let user = self.ensure_identity_user_for_live_read().await?;
                self.prepare_bank_payment_adapter(&user, ledger).await?;
                let Some(adapter) = self.bank_payment_adapter.as_ref() else {
                    return self.fail("银行到款自动续接后会话未建立");
                };
                result = adapter.read_ledger_with_proof().await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_bank_payment_session();
                    return self.fail("银行到款自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(read) => {
                    self.bank_payment_proof = Some(read.proof);
                    if !self.bank_payment_service_is_proven() {
                        return self.fail("银行到款服务会话证明未确认，请重新建立服务会话");
                    }
                    self.last_error = None;
                    self.last_bank_payment_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "bank_payment");
                    let receipt_count = read.value.receipt_count();
                    let months = read
                        .value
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
                    Ok(BankPaymentLedgerResultDto {
                        months,
                        receipt_count: u32::try_from(receipt_count).unwrap_or(u32::MAX),
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_bank_payment_failure_code = Some(reason);
                    Err(self.record_business_failure("bank_payment", "bank_payment_ledger", reason))
                }
            }
        })
        .await
    }

    /// Prepares the graduate-income adapter inside the already-confirmed INFO
    /// session.  It has its own campus host and mapping, so it is prepared
    /// separately from the payroll adapter.
    async fn ensure_graduate_income_reader_session(
        &mut self,
        user: &UserIdentity,
    ) -> Result<(), String> {
        if self.graduate_income_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.graduate_income_adapter.is_some()
            || self.graduate_income_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_graduate_income_adapter(user).await
    }

    async fn prepare_graduate_income_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        self.invalidate_graduate_income_session();
        self.ensure_info_session(user).await?;

        let transport = self.identity.transport().clone();
        let handoff = match self.info_adapter.as_ref() {
            Some(info) => {
                info.additional_roaming(crate::bank_read::GRADUATE_INCOME_WEBVPN_TARGET)
                    .await
            }
            None => return Err(self.record_error("INFO 服务会话尚未建立")),
        };
        let roaming_url = handoff.map_err(|error| {
            self.record_business_failure(
                "graduate_income",
                "graduate_income_handoff",
                info_failure_code(&error),
            )
        })?;
        let mut base_url = Url::parse(roaming_url.as_str())
            .map_err(|_| self.record_error("研究生收入 roaming URL is invalid"))?;
        let expected =
            Url::parse(GRADUATE_INCOME_WEBVPN_BASE_URL).expect("static graduate mapping");
        if !base_url.path().starts_with(expected.path()) {
            return Err(self.record_business_failure(
                "graduate_income",
                "graduate_income_handoff",
                "graduate_income_mapping_rejected",
            ));
        }
        base_url.set_path(expected.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter = GraduateIncomeAdapter::try_with_transport(base_url, transport)
            .map_err(|error| self.record_error(format!("研究生收入 adapter: {error}")))?;
        self.graduate_income_adapter = Some(adapter);
        Ok(())
    }

    /// Reads one page of graduate-income records for a `YYYYMMDD` date range.
    ///
    /// The page is read live every time and never served from a cached copy.
    /// The service's own record identifier stays inside Rust: it is an internal
    /// row key, not something any caller addresses.
    pub async fn load_graduate_income_result(
        &mut self,
        begin: &str,
        end: &str,
    ) -> Result<GraduateIncomeResultDto, String> {
        crate::telemetry::observe("graduate_income", "load_graduate_income_result", async {
            self.allow_live_operation()?;
            // The date range is a caller argument, so it is validated before
            // any session work: an invalid argument must not cost a handoff,
            // and its free text must never reach the service.
            if let Err(error) = GraduateIncomeProfile::standard().list_request(begin, end) {
                self.last_graduate_income_failure_code = Some(error.diagnostic_code());
                return Err(self.record_business_failure(
                    "graduate_income",
                    "graduate_income_list",
                    error.diagnostic_code(),
                ));
            }
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_graduate_income_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.graduate_income_adapter.as_ref() else {
                    return self.fail("研究生收入服务会话未建立");
                };
                adapter.read_list_with_proof(begin, end).await
            };
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_graduate_income_session();
                if let Err(error) = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await
                {
                    return Err(self.record_error(format!("研究生收入自动续接失败: {error}")));
                }
                let user = self.ensure_identity_user_for_live_read().await?;
                self.prepare_graduate_income_adapter(&user).await?;
                let Some(adapter) = self.graduate_income_adapter.as_ref() else {
                    return self.fail("研究生收入自动续接后会话未建立");
                };
                result = adapter.read_list_with_proof(begin, end).await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_graduate_income_session();
                    return self.fail("研究生收入自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(read) => {
                    self.graduate_income_proof = Some(read.proof);
                    if !self.graduate_income_service_is_proven() {
                        return self.fail("研究生收入服务会话证明未确认，请重新建立服务会话");
                    }
                    self.last_error = None;
                    self.last_graduate_income_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "graduate_income");
                    let records = read
                        .value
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
                    Ok(GraduateIncomeResultDto {
                        records,
                        total: read.value.total,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_graduate_income_failure_code = Some(reason);
                    Err(self.record_business_failure(
                        "graduate_income",
                        "graduate_income_list",
                        reason,
                    ))
                }
            }
        })
        .await
    }

    /// Prepares the sports-venue adapter inside the already-confirmed INFO
    /// session.  The venue application has its own campus host and WebVPN
    /// mapping, so it is prepared on its own handoff.
    async fn ensure_sports_reader_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.sports_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.sports_adapter.is_some()
            || self.sports_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_sports_adapter(user).await
    }

    async fn prepare_sports_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        self.invalidate_sports_session();
        self.ensure_info_session(user).await?;
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(user)
        {
            return self.fail("体育场馆服务会话用户不匹配");
        }
        if !self.service_session_is_proven(ServiceId::Info) {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }

        // Each sports read starts at its own fixed mapping. Match the
        // reference's operation-first default wrapper: after a GET-stage
        // failure, take one allowlisted INFO roam and retry the read once. Do
        // not duplicate the reference wrapper's separate identity re-login
        // path. The INFO session above authenticates the mapping, and the
        // adapter retains its expiry classification.
        // The mapping path is this constant's, but the origin must stay the
        // INFO session's own WebVPN origin: a second, hard-coded origin would
        // split the Cookie and handoff boundary that `ensure_info_session`
        // deliberately keeps single.
        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(SPORTS_WEBVPN_BASE_URL).expect("static sports mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let mut adapter =
            SportsAdapter::try_with_transport(base_url, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("sports adapter: {error}")))?;
        if let Ok(token) = self.establish_sports_venue_token(&adapter).await {
            adapter.set_venue_token(token);
        }
        self.sports_adapter = Some(adapter);
        Ok(())
    }

    async fn establish_sports_venue_token(
        &self,
        adapter: &SportsAdapter,
    ) -> Result<String, String> {
        let mut current_url = adapter
            .fetch_venue_cas_login_url()
            .await
            .map_err(|e| format!("sports_venue_cas_list: {e}"))?;
        let transport = self.identity.transport();

        for _ in 0..12 {
            if current_url.host_str() == Some("www.sports.tsinghua.edu.cn")
                && current_url.path().ends_with("/login.html")
            {
                let mut uni_token = None;
                let mut ext_info = String::new();
                for (k, v) in current_url.query_pairs() {
                    if k == "uniToken" && !v.is_empty() {
                        uni_token = Some(v.into_owned());
                    } else if k == "extInfo" {
                        ext_info = v.into_owned();
                    }
                }
                if let Some(uni_token) = uni_token {
                    return adapter
                        .exchange_venue_cas_token(&uni_token, &ext_info)
                        .await
                        .map_err(|e| format!("sports_venue_cas_token: {e}"));
                }
            }

            let response = transport
                .send(transport.client().get(current_url.clone()))
                .await
                .map_err(|e| format!("sports_venue_sso_http: {e}"))?;
            let status = response.status();
            let final_url = response.url().clone();
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| final_url.join(v).ok());
            let body = crate::telemetry::timing::read_text(response)
                .await
                .map_err(|e| format!("sports_venue_sso_body: {e}"))?;

            if let Some(next_url) = location {
                current_url = next_url;
                continue;
            }
            if final_url.host_str() == Some("www.sports.tsinghua.edu.cn")
                && final_url.path().ends_with("/login.html")
            {
                current_url = final_url;
                continue;
            }
            if final_url.host_str() == Some("id.tsinghua.edu.cn") {
                let page = crate::identity_execution::IdentityHttpResponse::from_service_navigation(
                    status,
                    final_url.clone(),
                    None,
                    body,
                );
                if let Some(checked) = self
                    .identity
                    .identity()
                    .continue_service_check_single(&page, &self.fingerprint)
                    .await
                    .map_err(|e| format!("sports_venue_check_single: {e}"))?
                {
                    if let Some(next_url) = checked.redirect_location {
                        current_url = next_url;
                        continue;
                    }

                    if let Some(href) = crate::campus_html::scan(checked.body(), "a")
                        .ok()
                        .and_then(|anchors| {
                            anchors.into_iter().find_map(|a| {
                                let href = a.attr("href")?;
                                if href.contains("sports.tsinghua.edu.cn") {
                                    checked.final_url.join(href).ok()
                                } else {
                                    None
                                }
                            })
                        })
                    {
                        current_url = href;
                        continue;
                    }
                    current_url = checked.final_url;
                    continue;
                }
            }
            break;
        }
        Err("sports_venue_sso_incomplete".to_owned())
    }

    /// Reads one venue's limits, configured phone number, and slot list for one
    /// date.
    ///
    /// The venue's availability is read live on every request and never served
    /// from a cached copy: a retained slot list would present a taken court as
    /// free.
    pub async fn load_sports_resources_result(
        &mut self,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<SportsResourcesResultDto, String> {
        crate::telemetry::observe("sports", "load_sports_resources_result", async {
            self.allow_live_operation()?;
            // The venue arguments are caller input, so they are bounded before
            // any session work: a refused argument must not cost a handoff, and
            // its text must never reach the service.
            if let Err(error) = SportsProfile::standard().resources_requests(gym_id, item_id, date)
            {
                let reason = error.diagnostic_code();
                self.last_sports_failure_code = Some(reason);
                return Err(self.record_business_failure("sports", "sports_resources", reason));
            }
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_sports_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.sports_adapter.as_ref() else {
                    return self.fail("体育场馆服务会话未建立");
                };
                adapter
                    .read_resources_with_proof(gym_id, item_id, date)
                    .await
            };
            if result.is_err() {
                let first_read_expired =
                    matches!(&result, Err(error) if error.is_session_expired());
                if let Err(reason) = self
                    .roam_default_after_read_failure(crate::sports_read::SPORTS_WEBVPN_TARGET)
                    .await
                {
                    if first_read_expired {
                        self.invalidate_sports_session();
                    }
                    self.last_sports_failure_code = Some(reason);
                    return Err(self.record_business_failure("sports", "sports_roam", reason));
                }
                let Some(adapter) = self.sports_adapter.as_ref() else {
                    return self.fail("体育场馆服务会话未建立");
                };
                result = adapter
                    .read_resources_with_proof(gym_id, item_id, date)
                    .await;
            }
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_sports_session();
            }
            match result {
                Ok(read) => {
                    self.sports_proof = Some(read.proof);
                    if !self.sports_service_is_proven() {
                        return self.fail("体育场馆服务会话证明未确认，请重新建立服务会话");
                    }
                    let mut resources = read.value;
                    self.last_error = None;
                    self.last_sports_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "sports");
                    // The slot list is what makes a booking possible, so the
                    // rows this read returned are reduced to the facts an order
                    // body needs and kept under opaque selectors.  A caller
                    // therefore names a slot by a handle from this read, and the
                    // venue's own booking hash never itself crosses the bridge.
                    self.confirm_sports_slots(&mut resources, &user);
                    Ok(SportsResourcesResultDto {
                        resources,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_sports_failure_code = Some(reason);
                    Err(self.record_business_failure("sports", "sports_resources", reason))
                }
            }
        })
        .await
    }

    /// Reads the account's unpaid reservations followed by its paid ones.
    pub async fn load_sports_records_result(&mut self) -> Result<SportsRecordsResultDto, String> {
        crate::telemetry::observe("sports", "load_sports_records_result", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_sports_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.sports_adapter.as_ref() else {
                    return self.fail("体育场馆服务会话未建立");
                };
                adapter.read_records_with_proof().await
            };
            if result.is_err() {
                let first_read_expired =
                    matches!(&result, Err(error) if error.is_session_expired());
                if let Err(reason) = self
                    .roam_default_after_read_failure(crate::sports_read::SPORTS_WEBVPN_TARGET)
                    .await
                {
                    if first_read_expired {
                        self.invalidate_sports_session();
                    }
                    self.last_sports_failure_code = Some(reason);
                    return Err(self.record_business_failure("sports", "sports_roam", reason));
                }
                let Some(adapter) = self.sports_adapter.as_ref() else {
                    return self.fail("体育场馆服务会话未建立");
                };
                result = adapter.read_records_with_proof().await;
            }
            if matches!(&result, Err(error) if error.is_session_expired()) {
                self.invalidate_sports_session();
            }
            match result {
                Ok(read) => {
                    self.sports_proof = Some(read.proof);
                    if !self.sports_service_is_proven() {
                        return self.fail("体育场馆服务会话证明未确认，请重新建立服务会话");
                    }
                    let mut records = read.value;
                    self.last_error = None;
                    self.last_sports_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "sports");
                    // The rows this read returned are reduced to the facts a
                    // withdrawal needs and kept under opaque selectors, so a
                    // caller names a reservation by a handle from this read and
                    // the venue's own booking identifier never crosses the
                    // bridge.
                    self.confirm_sports_reservations(&mut records, &user);
                    Ok(SportsRecordsResultDto {
                        records,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_sports_failure_code = Some(reason);
                    Err(self.record_business_failure("sports", "sports_records", reason))
                }
            }
        })
        .await
    }

    /// Prepares the course-reserve adapter inside the already-confirmed INFO
    /// session.
    ///
    /// Like the other INFO-hosted readers, no business read happens here: the
    /// search that follows owns its own expiry classification. The adapter
    /// addresses the course-reserve application's own fixed WebVPN mapping;
    /// its reference Identity recovery is handled separately only after the
    /// read reports an expired session.
    async fn ensure_reserves_reader_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.reserves_service_is_proven() {
            return Ok(());
        }
        let context_exists = self.reserves_adapter.is_some()
            || self.reserves_proof.is_some()
            || self.info_session_context_exists();
        if context_exists && !self.service_session_is_proven(ServiceId::Info) {
            self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await
                .map_err(|error| self.record_error(format!("INFO 自动续接失败: {error}")))?;
        }
        self.prepare_reserves_adapter(user).await
    }

    async fn prepare_reserves_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        self.invalidate_reserves_session();
        self.ensure_info_session(user).await?;
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(user)
        {
            return self.fail("教参服务会话用户不匹配");
        }
        if !self.service_session_is_proven(ServiceId::Info) {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }

        // The course-reserve catalogue is addressed at its own fixed WebVPN
        // mapping, exactly as the reference client does: `searchReservesLib`
        // calls the absolute `RESERVES_LIB_SEARCH` URL, whose mapping root is
        // this constant.  The reference's `"id"` roam policy is only its
        // expiry-recovery path — it performs a campus identity login. The
        // Runtime dispatches that fixed Identity route only after an expired
        // read; no INFO roam is sent here. The INFO session above is still the
        // precondition, and the adapter keeps its own expiry classification.
        // The mapping path is this constant's, but the origin must stay the
        // INFO session's own WebVPN origin: a second, hard-coded origin would
        // split the Cookie and handoff boundary that `ensure_info_session`
        // deliberately keeps single.
        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(RESERVES_WEBVPN_BASE_URL).expect("static reserves mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter =
            ReservesAdapter::try_with_transport(base_url, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("reserves adapter: {error}")))?;
        self.reserves_adapter = Some(adapter);
        Ok(())
    }

    /// Reads one page of the course-reserve catalogue for a book name.
    ///
    /// The page is read live every time and never served from a cached copy: a
    /// retained page would present a superseded holding as the current one.  A
    /// page that did not carry the service's own result counter is reported as a
    /// failure, never as an empty catalogue.
    pub async fn load_reserves_search_result(
        &mut self,
        book_name: &str,
        page: u32,
    ) -> Result<ReservesSearchResultDto, String> {
        crate::telemetry::observe("reserves", "load_reserves_search_result", async {
            self.allow_live_operation()?;
            // The caller's book name and page are bounded before any session
            // work, so a refused argument never costs a handoff and its text
            // never reaches the service.
            if let Err(error) = crate::reserves_read::encode_book_name(book_name) {
                let reason = error.diagnostic_code();
                self.last_reserves_failure_code = Some(reason);
                return Err(self.record_business_failure("reserves", "reserves_search", reason));
            }
            if page == 0 || page > crate::reserves_read::MAX_RESERVES_PAGE {
                self.last_reserves_failure_code = Some("reserves_config");
                return Err(self.record_business_failure(
                    "reserves",
                    "reserves_search",
                    "reserves_config",
                ));
            }
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_reserves_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.reserves_adapter.as_ref() else {
                    return self.fail("教参服务会话未建立");
                };
                adapter.search_with_proof(book_name, page).await
            };
            if result.is_err() {
                self.invalidate_reserves_session();
                self.establish_identity_app_target(&user, ServiceSecondFactorTarget::Reserves)
                    .await?;
                self.prepare_reserves_adapter(&user).await?;
                let Some(adapter) = self.reserves_adapter.as_ref() else {
                    return self.fail("教参自动续接后会话未建立");
                };
                result = adapter.search_with_proof(book_name, page).await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_reserves_session();
                    return self.fail("教参自动续接后仍已过期，请重新建立");
                }
            }
            match result {
                Ok(read) => {
                    self.reserves_proof = Some(read.proof);
                    if !self.reserves_service_is_proven() {
                        return self.fail("教参服务会话证明未确认，请重新建立服务会话");
                    }
                    identity_app_auth::confirm_business_read(
                        self,
                        ServiceSecondFactorTarget::Reserves,
                    );
                    self.last_error = None;
                    self.last_reserves_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "reserves_search");
                    Ok(ReservesSearchResultDto {
                        books: read.value.books,
                        total: read.value.total,
                        page_count: read.value.page_count,
                        page,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_reserves_failure_code = Some(reason);
                    Err(self.record_business_failure("reserves", "reserves_search", reason))
                }
            }
        })
        .await
    }

    /// Reads one catalogue book's detail page, addressed by a reference this
    /// runtime's current search produced.
    pub async fn load_reserves_detail_result(
        &mut self,
        reference: &ReservesRef,
    ) -> Result<ReservesDetailResultDto, String> {
        crate::telemetry::observe("reserves", "load_reserves_detail_result", async {
            self.allow_live_operation()?;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_reserves_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.reserves_adapter.as_ref() else {
                    return self.fail("教参服务会话未建立");
                };
                adapter.detail_with_proof(reference).await
            };
            if result.is_err() {
                self.establish_identity_app_target(&user, ServiceSecondFactorTarget::Reserves)
                    .await?;
                // Keep this adapter alive across the Identity callback: its
                // opaque reference resolves to the book id from the search
                // that this same runtime performed, matching the reference's
                // captured book id without exposing it to the caller.
                let Some(adapter) = self.reserves_adapter.as_ref() else {
                    return self.fail("教参自动续接后会话未建立");
                };
                result = adapter.detail_with_proof(reference).await;
                if matches!(&result, Err(error) if error.is_session_expired()) {
                    self.invalidate_reserves_session();
                }
            }
            match result {
                Ok(read) => {
                    self.reserves_proof = Some(read.proof);
                    if !self.reserves_service_is_proven() {
                        return self.fail("教参服务会话证明未确认，请重新建立服务会话");
                    }
                    identity_app_auth::confirm_business_read(
                        self,
                        ServiceSecondFactorTarget::Reserves,
                    );
                    self.last_error = None;
                    self.last_reserves_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "reserves_detail");
                    Ok(ReservesDetailResultDto {
                        book: read.value,
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_reserves_failure_code = Some(reason);
                    Err(self.record_business_failure("reserves", "reserves_detail", reason))
                }
            }
        })
        .await
    }

    /// Prepares CAB's fixed WebVPN adapter and mirrors the reference's
    /// process-local `accNo` sentinel. A fresh Runtime must complete CAB's
    /// Identity handoff even if an unauthenticated `userInfo` probe happens to
    /// return the active PID; after a successful CAB login, `userInfo.pid` is
    /// checked before each later read.
    async fn ensure_library_room_reader_session(
        &mut self,
        user: &UserIdentity,
    ) -> Result<(), String> {
        if !self.service_session_is_proven(ServiceId::Identity)
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
                .as_ref()
                != Some(user)
        {
            return Err(self.record_business_failure(
                "library_room",
                "library_room_identity",
                "identity_account_binding",
            ));
        }

        if self.library_room_adapter.is_none() {
            self.prepare_library_room_adapter(user).await?;
        }
        if library_room_identity_handoff_needed(
            self.library_room_account_pid.as_deref(),
            &user.username,
        ) {
            // `thu-info-lib` starts with accNo = -1 and short-circuits directly
            // to cabLogin. PID equality alone is not evidence that CAB's app
            // session/cookies have been established in this Runtime.
            return self.login_library_room_session(user).await;
        }
        let account = {
            let Some(adapter) = self.library_room_adapter.as_ref() else {
                return self.fail("研读间服务会话未建立");
            };
            adapter.read_account_info().await
        };
        match account {
            Ok(account) if account.pid == user.username => Ok(()),
            Ok(_) => self.login_library_room_session(user).await,
            Err(error) if error.requires_identity_recovery() || error.is_service_rejected() => {
                self.login_library_room_session(user).await
            }
            Err(error) => Err(self.record_business_failure(
                "library_room",
                "library_room_identity",
                error.diagnostic_code(),
            )),
        }
    }

    async fn prepare_library_room_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        self.invalidate_library_room_session();
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .as_ref()
            != Some(user)
        {
            return Err(self.record_business_failure(
                "library_room",
                "library_room_identity",
                "identity_account_binding",
            ));
        }
        if !self.service_session_is_proven(ServiceId::Identity) {
            return Err(self.record_error("统一认证会话尚未建立"));
        }

        // Keep the configured WebVPN origin and replace only its path with
        // CAB's source-pinned mapping. Identity and CAB calls share this
        // Runtime's Cookie jar.
        let mut base_url = self.webvpn_identity_config.webvpn_origin().clone();
        let mapping =
            Url::parse(LIBRARY_ROOM_WEBVPN_BASE_URL).expect("static library-room mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter =
            LibraryRoomAdapter::try_with_transport(base_url, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("library_room adapter: {error}")))?;
        self.library_room_adapter = Some(adapter);
        Ok(())
    }

    async fn login_library_room_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        let auth_address = {
            let Some(adapter) = self.library_room_adapter.as_ref() else {
                return self.fail("研读间服务会话未建立");
            };
            adapter.read_identity_address().await.map_err(|error| {
                self.record_business_failure(
                    "library_room",
                    "library_room_identity",
                    error.diagnostic_code(),
                )
            })?
        };
        self.establish_cab_identity_app_target(user, &auth_address)
            .await?;

        let account = {
            let Some(adapter) = self.library_room_adapter.as_ref() else {
                return self.fail("研读间服务会话未建立");
            };
            adapter.read_account_info().await.map_err(|error| {
                self.record_business_failure(
                    "library_room",
                    "library_room_identity",
                    error.diagnostic_code(),
                )
            })?
        };
        if account.pid != user.username {
            self.library_room_account_pid = None;
            return Err(self.record_business_failure(
                "library_room",
                "library_room_identity",
                "identity_account_binding",
            ));
        }
        self.library_room_account_pid = Some(account.pid);
        Ok(())
    }

    /// Reads the CAB study-room catalogue of kinds and reservable devices.
    ///
    /// The catalogue is read live every time and never served from a cached
    /// copy: a device can be withdrawn or reopened between requests.  A response
    /// that did not carry the service's own envelope is reported as a failure,
    /// never as an empty catalogue.
    pub async fn load_library_room_catalog_result(
        &mut self,
    ) -> Result<LibraryRoomCatalogResultDto, String> {
        crate::telemetry::observe("library_room", "load_library_room_catalog_result", async {
            self.allow_live_operation()?;
            // The code a previous read refused with is dropped here, so a
            // failure this read reports is always this read's own.  Without
            // this, a window refused earlier would be reported for a later
            // session failure that has nothing to do with it.
            self.last_library_room_failure_code = None;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_library_room_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.library_room_adapter.as_ref() else {
                    return self.fail("研读间服务会话未建立");
                };
                adapter.read_catalog_with_proof().await
            };
            if matches!(&result, Err(error) if error.requires_identity_recovery()) {
                self.library_room_account_pid = None;
                self.library_room_proof = None;
                self.login_library_room_session(&user).await?;
                let Some(adapter) = self.library_room_adapter.as_ref() else {
                    return self.fail("研读间自动续接后会话未建立");
                };
                result = adapter.read_catalog_with_proof().await;
                if let Err(error) = &result
                    && error.requires_identity_recovery()
                {
                    self.library_room_account_pid = None;
                    self.library_room_proof = None;
                    return Err(self.record_business_failure(
                        "library_room",
                        "library_room_catalog",
                        error.diagnostic_code(),
                    ));
                }
            }
            match result {
                Ok(read) => {
                    self.library_room_proof = Some(read.proof);
                    if !self.library_room_service_is_proven() {
                        return self.fail("研读间服务会话证明未确认，请重新建立服务会话");
                    }
                    identity_app_auth::confirm_business_read(
                        self,
                        ServiceSecondFactorTarget::LibraryRoom,
                    );
                    self.last_error = None;
                    self.last_library_room_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "library_room_catalog");
                    let count = read.value.room_count();
                    Ok(LibraryRoomCatalogResultDto {
                        kinds: library_room_catalog_dto(read.value),
                        room_count: u32::try_from(count).unwrap_or(u32::MAX),
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_library_room_failure_code = Some(reason);
                    Err(self.record_business_failure(
                        "library_room",
                        "library_room_catalog",
                        reason,
                    ))
                }
            }
        })
        .await
    }

    /// Reads the account's own study-room reservations for one bounded window.
    pub async fn load_library_room_records_result(
        &mut self,
        begin: &str,
        end: &str,
    ) -> Result<LibraryRoomRecordsResultDto, String> {
        crate::telemetry::observe("library_room", "load_library_room_records_result", async {
            self.allow_live_operation()?;
            // The window is bounded before any session work, so a refused
            // argument never costs a handoff and its text never reaches the
            // service.  The adapter revalidates it as well.
            if crate::library_room_read::LibraryRoomProfile::standard()
                .records_request(begin, end)
                .is_err()
            {
                self.last_library_room_failure_code = Some("library_room_window");
                return Err(self.record_business_failure(
                    "library_room",
                    "library_room_records",
                    "library_room_window",
                ));
            }
            self.last_library_room_failure_code = None;
            let user = self.ensure_identity_user_for_live_read().await?;
            self.ensure_library_room_reader_session(&user).await?;

            let mut result = {
                let Some(adapter) = self.library_room_adapter.as_ref() else {
                    return self.fail("研读间服务会话未建立");
                };
                adapter.read_records_with_proof(begin, end).await
            };
            if matches!(&result, Err(error) if error.requires_identity_recovery()) {
                self.library_room_account_pid = None;
                self.library_room_proof = None;
                self.login_library_room_session(&user).await?;
                let Some(adapter) = self.library_room_adapter.as_ref() else {
                    return self.fail("研读间自动续接后会话未建立");
                };
                result = adapter.read_records_with_proof(begin, end).await;
                if let Err(error) = &result
                    && error.requires_identity_recovery()
                {
                    self.library_room_account_pid = None;
                    self.library_room_proof = None;
                    return Err(self.record_business_failure(
                        "library_room",
                        "library_room_records",
                        error.diagnostic_code(),
                    ));
                }
            }
            match result {
                Ok(read) => {
                    self.library_room_proof = Some(read.proof);
                    if !self.library_room_service_is_proven() {
                        return self.fail("研读间服务会话证明未确认，请重新建立服务会话");
                    }
                    identity_app_auth::confirm_business_read(
                        self,
                        ServiceSecondFactorTarget::LibraryRoom,
                    );
                    self.last_error = None;
                    self.last_library_room_failure_code = None;
                    self.persist_resume_state_after_live_read(&user, "library_room_records");
                    Ok(LibraryRoomRecordsResultDto {
                        records: read
                            .value
                            .into_iter()
                            .map(library_room_record_dto)
                            .collect(),
                        generated_at: Utc::now().to_rfc3339(),
                        source: "live".to_owned(),
                        status: "ready".to_owned(),
                        error: None,
                    })
                }
                Err(error) => {
                    let reason = error.diagnostic_code();
                    self.last_library_room_failure_code = Some(reason);
                    Err(self.record_business_failure(
                        "library_room",
                        "library_room_records",
                        reason,
                    ))
                }
            }
        })
        .await
    }

    async fn ensure_campus_card_reader_session(&mut self) -> Result<(), String> {
        if self.service_session_is_proven(ServiceId::CampusCard) {
            return Ok(());
        }
        let context_exists = self.card_session.is_some()
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::CampusCard)
                .state
                != ServiceSessionState::Anonymous
            || self
                .automatic_refresh_attempted
                .contains(&ServiceId::CampusCard)
            || self
                .automatic_refresh_results
                .contains_key(&ServiceId::CampusCard);
        if !context_exists {
            return self.fail("校园卡服务会话未建立");
        }
        self.invalidate_service_session(ServiceId::CampusCard);
        self.refresh_nonacademic_service_after_expiry(ServiceId::CampusCard)
            .await
            .map_err(|error| self.record_error(format!("校园卡服务自动续接失败: {error}")))?;
        if !self.service_session_is_proven(ServiceId::CampusCard) {
            return self.fail("校园卡服务自动续接后会话未确认");
        }
        Ok(())
    }

    async fn ensure_classroom_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.classroom_service_is_proven() {
            return Ok(());
        }
        self.invalidate_classroom_session();
        self.ensure_info_session(user).await?;

        let transport = self.identity.transport().clone();
        let handoff = match self.info_adapter.as_ref() {
            Some(info) => info.additional_roaming(CLASSROOM_ROAM_SELECTOR).await,
            None => return Err(self.record_error("INFO 服务会话尚未建立")),
        };
        let roaming_url = handoff.map_err(|error| {
            self.record_business_failure(
                "classroom",
                "classroom_handoff",
                info_failure_code(&error),
            )
        })?;
        let mut base_url = Url::parse(roaming_url.as_str())
            .map_err(|_| self.record_error("classroom roaming URL is invalid"))?;
        let expected = Url::parse(REGISTRAR_WEBVPN_BASE_URL).expect("static classroom mapping");
        if !base_url.path().starts_with(expected.path()) {
            return Err(self.record_business_failure(
                "classroom",
                "classroom_handoff",
                "classroom_mapping_rejected",
            ));
        }
        // The query was consumed by the preceding handoff. Only the proved
        // target mapping configures subsequent read endpoints.
        base_url.set_path(expected.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter = ClassroomReadAdapter::try_with_transport(base_url, transport)
            .map_err(|error| self.record_error(format!("classroom adapter: {error}")))?;
        let buildings = match adapter.read_buildings().await {
            Ok(buildings) => buildings,
            Err(error) => {
                self.invalidate_classroom_session();
                return Err(self.record_business_failure(
                    "classroom",
                    "classroom_read",
                    error.diagnostic_code(),
                ));
            }
        };
        self.classroom_adapter = Some(adapter);
        self.classroom_buildings = Some(buildings);
        if self.classroom_service_is_proven() {
            Ok(())
        } else {
            self.invalidate_classroom_session();
            Err(self.record_error("教室服务会话建立状态未确认"))
        }
    }

    async fn ensure_electricity_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        let flow = self.configured_electricity_flow()?;
        self.ensure_electricity_with_flow(user, &flow).await
    }

    /// Prepares the physical-education adapter inside the shared INFO session.
    /// The live read belongs to `load_physical_exam_result`, which applies the
    /// operation-first fallback once without issuing a setup probe first.
    async fn prepare_physical_exam_adapter(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.physical_exam_service_is_proven() {
            return Ok(());
        }
        self.invalidate_physical_exam_session();
        self.ensure_info_session(user).await?;
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(user)
        {
            return self.fail("体测成绩服务会话用户不匹配");
        }
        if !self.service_session_is_proven(ServiceId::Info) {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }

        // Keep the adapter on the INFO session's WebVPN origin, but pin its
        // path to the registrar's fixed physical-exam mapping. The selector and
        // mapping never come from an untrusted handoff response.
        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(REGISTRAR_WEBVPN_BASE_URL).expect("static physical-exam mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);
        let adapter =
            PhysicalExamAdapter::try_with_transport(base_url, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("physical-exam adapter: {error}")))?;
        self.physical_exam_adapter = Some(adapter);
        Ok(())
    }

    async fn establish_electricity_read_at(&mut self, base: Url) -> Result<(), String> {
        if !self.service_session_is_proven(ServiceId::Info) {
            return self.fail("INFO 服务会话尚未建立");
        }
        let adapter =
            DormElectricityAdapter::try_with_transport(base, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("electricity adapter: {error}")))?;
        let read = match adapter.read_remainder_with_proof().await {
            Ok(read) => read,
            Err(error) => {
                self.invalidate_electricity_session();
                return Err(self.record_business_failure(
                    "electricity",
                    "electricity_read",
                    error.diagnostic_code(),
                ));
            }
        };
        self.electricity_proof = Some(read.proof);
        self.electricity_remainder_prefetch = Some(read.value);
        self.electricity_adapter = Some(adapter);
        Ok(())
    }

    async fn ensure_info_and_library(&mut self, user: &UserIdentity) -> Result<(), String> {
        // INFO is a bootstrap prerequisite, not a requirement to re-prove an
        // independently established Library capability on every UI action.
        if self.service_session_is_proven(ServiceId::Library) {
            return Ok(());
        }
        // A cache-backed area/segment read may be the first operation after a
        // previously proved Library session expired. Route that case through
        // the shared bounded refresh gate; directly starting a fresh library
        // handoff here would let repeated stale-cache reads replay it.
        let library_context_exists = self.library_adapter.is_some()
            || self.service_recovery_context_exists(ServiceId::Library)
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Library)
                .state
                != ServiceSessionState::Anonymous;
        if library_context_exists {
            return self.ensure_library_reader_session().await;
        }
        let _ = user;
        self.refresh_nonacademic_service_after_expiry(ServiceId::Library)
            .await
    }

    /// Establish INFO and the Library read capability for a first-ever
    /// Library read, or for the bounded Library expiry-recovery path. This is
    /// deliberately separate from `ensure_info_and_library`: the latter is a
    /// reader-side dispatcher and must not be reachable again from the
    /// non-academic refresh implementation, otherwise Rust sees an async
    /// recursion even though the runtime invalidates the expired session.
    async fn establish_info_and_library_fresh(
        &mut self,
        user: &UserIdentity,
    ) -> Result<(), String> {
        self.ensure_info_session(user).await?;
        if self.library_adapter.is_some()
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Library)
                .state
                != ServiceSessionState::Anonymous
        {
            self.invalidate_service_session(ServiceId::Library);
        }
        // THUInfo getLibraryList has no roaming policy. The authenticated
        // booking-token SSO is separate and is not needed for this area read.
        // The mapping path is this constant's, but the origin must stay the
        // INFO session's own WebVPN origin: a second, hard-coded origin would
        // split the Cookie and handoff boundary that `ensure_info_session`
        // deliberately keeps single.  `ensure_info_session` above is what
        // makes the adapter available here.
        let mut base = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(LIBRARY_WEBVPN_BASE_URL).expect("static library mapping");
        base.set_path(mapping.path());
        base.set_query(None);
        base.set_fragment(None);
        self.establish_library_read_at(user, base).await
    }

    async fn establish_library_read_at(
        &mut self,
        user: &UserIdentity,
        base: Url,
    ) -> Result<(), String> {
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(user)
        {
            return self.fail("图书馆会话用户不匹配");
        }
        if !self.service_session_is_proven(ServiceId::Info) {
            return self.fail("INFO 服务会话尚未建立");
        }
        let library =
            LibraryReadAdapter::try_with_transport(base, self.identity.transport().clone())
                .map_err(|error| self.record_error(format!("library adapter: {error}")))?;
        self.coordinator
            .begin_authentication(ServiceId::Library)
            .map_err(|error| self.record_error(format!("library session: {error}")))?;
        let area_tree = match library.read_area_tree().await {
            Ok(tree) => tree,
            Err(error) => {
                self.invalidate_service_session(ServiceId::Library);
                return Err(self.record_error(format!("library session: {error}")));
            }
        };
        // Keep the server-validated section selectors available to later live
        // segment reads in this Runtime. The durable segment cache does not
        // rely on this process-local set, but a cache miss must never dispatch
        // an arbitrary caller-supplied section id.
        self.remember_library_section_ids(&area_tree.areas);
        if let Err(error) =
            self.coordinator
                .mark_authenticated(ServiceId::Library, user.clone(), None, None, None)
        {
            self.invalidate_service_session(ServiceId::Library);
            return Err(self.record_error(format!("library session: {error}")));
        }
        self.library_adapter = Some(library);
        self.library_area_tree_prefetch = Some(area_tree);
        Ok(())
    }

    fn ensure_card_client(&mut self) -> Result<(), String> {
        if self.card_client.is_some() {
            return Ok(());
        }
        let card_config = CampusCardAdapterConfig::new(CAMPUS_CARD_BASE_URL)
            .map_err(|error| self.record_error(format!("campus card config: {error}")))?;
        let card = CampusCardClient::new(card_config, self.identity.transport().clone())
            .map_err(|error| self.record_error(format!("campus card adapter: {error}")))?;
        self.card_client = Some(card);
        Ok(())
    }

    fn configured_card_origin(&self) -> Result<Url, String> {
        let origin = self
            .card_client
            .as_ref()
            .map(|client| client.config().base_origin())
            .unwrap_or_else(|| CAMPUS_CARD_BASE_URL.to_owned());
        Url::parse(&origin).map_err(|_| "校园卡服务地址无效".to_owned())
    }

    /// Establishes the card portal's own identity handoff.  The card service
    /// does not accept the INFO roaming cookie by itself: the current public
    /// client first signs into the card-specific identity target, follows its
    /// direct card-origin handoff, and only then calls
    /// `/login/getUserInfoFromToken`.  All three steps reuse the primary
    /// identity transport and keep the password inside this Rust runtime.
    async fn ensure_card_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.service_session_is_proven(ServiceId::CampusCard) {
            return Ok(());
        }
        self.allow_new_identity_handoff()?;
        if !self.service_session_is_proven(ServiceId::Identity)
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
                .as_ref()
                != Some(user)
        {
            return Err("校园卡需要当前统一认证账号证明".into());
        }
        if self.card_auth_attempted {
            trace_session_reuse("campus_card", "initial_handoff_exhausted");
            let message =
                "校园卡认证已在本轮尝试（campus_card_auth_attempt_exhausted），不会自动重试"
                    .to_owned();
            self.last_error = Some(message.clone());
            return Err(message);
        }

        if self.card_session.is_some()
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::CampusCard)
                .state
                != ServiceSessionState::Anonymous
        {
            self.invalidate_service_session(ServiceId::CampusCard);
        }

        self.ensure_card_client()?;
        trace_session_reuse("campus_card", "probe_existing");
        match self.probe_and_bind_card_session(user).await {
            Ok(()) => {
                trace_session_reuse("campus_card", "cookies_verified");
                return Ok(());
            }
            Err(reason) if card_probe_allows_initial_handoff(&reason) => {
                // Try the existing Identity cookies at the card target once.
                // Restored App sessions intentionally retain no plaintext
                // password. That must not prevent a cookie-backed handoff.
                // A password is requested only if the target returns its
                // actual login form, and never submitted without authority.
                trace_session_reuse(
                    "campus_card",
                    if reason == "campus_card_probe_outer_failure" {
                        "probe_denied_initial_handoff"
                    } else {
                        "target_auth_required"
                    },
                );
            }
            Err(reason) => {
                // Unknown JSON/HTTP failures and another account are not
                // permission to submit credentials again.
                trace_session_reuse("campus_card", "no_reauthentication");
                return Err(reason);
            }
        }

        let card_login_path = format!("/do/off/ui/auth/login/form/{CAMPUS_CARD_SSO_TARGET}");
        let card_origin = self.configured_card_origin()?;

        // Claim before the first request; cancellation/unknown outcomes must
        // not trigger another automatic target login or ticket consumption.
        self.card_auth_attempted = true;
        let mut page = self
            .identity
            .identity()
            .fetch_login_page_at_path(&card_login_path)
            .await
            .map_err(|error| {
                self.record_card_session_error(format!("campus card identity page: {error}"))
            })?;
        let identity_client = self.identity.identity().client().clone();
        let mut trusted_continued = false;
        if card_target_from_identity_evidence(
            &identity_client,
            &page.final_url,
            page.status,
            page.redirect_location.as_ref(),
            page.body(),
            &card_origin,
        )
        .is_none()
        {
            if let Some(continuation) = self
                .identity
                .identity()
                .continue_service_check_single(&page, &self.fingerprint)
                .await
                .map_err(|_| self.record_error("校园卡免密码续接网络失败，请稍后重试"))?
            {
                page = continuation;
                trusted_continued = true;
            }
        }

        let handoff = if let Some(handoff) = card_target_from_identity_evidence(
            &identity_client,
            &page.final_url,
            page.status,
            page.redirect_location.as_ref(),
            page.body(),
            &card_origin,
        ) {
            handoff
        } else {
            if !page.status.is_success() {
                return Err(self.record_card_session_error(format!(
                    "campus card identity page returned HTTP {}",
                    page.status.as_u16()
                )));
            }
            if trusted_continued {
                if identity_client
                    .parse_login_page(page.body())
                    .second_factor_marker
                    .is_some()
                {
                    return self
                        .pause_for_service_second_factor(ServiceSecondFactorTarget::CampusCard)
                        .await;
                }
                return Err(self.record_error("校园卡免密码续接未确认，已保留其他会话"));
            }
            let page_evidence = identity_client.parse_login_page(page.body());
            if page_evidence.second_factor_marker.is_some() {
                return self
                    .pause_for_service_second_factor(ServiceSecondFactorTarget::CampusCard)
                    .await;
            }
            if !page_evidence.has_login_form
                || page_evidence
                    .failure
                    .as_ref()
                    .is_some_and(|failure| failure.reason != LoginFailureReason::Generic)
            {
                return self.fail("服务会话自动续接未完成，请重新建立服务会话");
            }
            let public_key = match page_evidence.sm2_public_key {
                Some(public_key) => public_key.value,
                None => {
                    return Err(self
                        .record_card_session_error("campus card identity page has no public key"));
                }
            };
            if self.primary_password.is_none() && !self.saved_credential_opt_in_matches(user) {
                if self.sdk_card_password_interaction
                    || (!self.persist_sessions && self.terminal_interactive_auth)
                {
                    self.pending_card_password = Some(card_auth::CardPasswordBoundary::new(
                        user.clone(),
                        public_key,
                        card_origin.clone(),
                    ));
                }
                return self.fail("campus_card_password_required");
            }
            let password = zeroize::Zeroizing::new(match self.primary_password.clone() {
                Some(password) => password,
                None => self.load_target_credential(user, ServiceSecondFactorTarget::CampusCard)?,
            });
            self.submit_card_target_password(user, &password, public_key)
                .await?
        };
        self.finish_card_handoff(user, handoff).await
    }

    async fn finish_card_handoff(
        &mut self,
        user: &UserIdentity,
        handoff: Url,
    ) -> Result<(), String> {
        let card_origin = self.configured_card_origin()?;
        if !same_origin(&handoff, &card_origin)
            || !handoff.username().is_empty()
            || handoff.password().is_some()
            || handoff.fragment().is_some()
        {
            return Err(self.record_card_session_error("校园卡服务跳转来源不匹配"));
        }
        let card_response = self
            .identity
            .transport()
            .send(self.identity.transport().client().get(handoff))
            .await
            .map_err(|error| {
                self.record_card_session_error(format!("campus card handoff: {error}"))
            })?;
        if !card_response.status().is_success() || !same_origin(card_response.url(), &card_origin) {
            return Err(self.record_card_session_error("校园卡服务会话未建立"));
        }

        self.probe_and_bind_card_session(user).await
    }

    async fn probe_and_bind_card_session(&mut self, user: &UserIdentity) -> Result<(), String> {
        let client = match self.card_client.clone() {
            Some(client) => client,
            None => return Err(self.record_card_session_error("校园卡适配器不可用")),
        };
        let expected = CampusCardAccountBinding::new(&user.username).map_err(|error| {
            self.record_card_session_error(format!("校园卡账号绑定无效: {error}"))
        })?;
        let business_stage = if self.card_auth_attempted {
            "card_probe_after_handoff"
        } else {
            "card_probe_before_handoff"
        };
        let session = client
            .probe_session_for_diagnostic(&expected)
            .await
            .map_err(|error| {
                let code=card_probe_reason(&error);
                tracing::warn!(target:"thukit::auth",event="card_session_probe",service="campus_card",business_stage,reason=code,outcome="rejected");
                let reason = code.to_owned();
                self.invalidate_service_session(ServiceId::CampusCard);
                self.last_error = Some("校园卡会话尚未通过服务证明，其他会话已保留".to_owned());
                reason
            })?;

        let state = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::CampusCard)
            .state;
        if state != ServiceSessionState::Authenticated {
            self.coordinator
                .begin_authentication(ServiceId::CampusCard)
                .map_err(|error| {
                    self.record_card_session_error(format!("校园卡 session: {error}"))
                })?;
            if let Err(error) = self.coordinator.mark_authenticated(
                ServiceId::CampusCard,
                user.clone(),
                None,
                None,
                None,
            ) {
                return Err(self.record_card_session_error(format!("校园卡 session: {error}")));
            }
        }
        self.card_session = Some(session);
        tracing::info!(target:"thukit::auth",event="card_session_probe",service="campus_card",business_stage,reason="verified",outcome="success");
        if self.service_session_is_proven(ServiceId::CampusCard) {
            self.recovery
                .target_credentials
                .remove(&ServiceSecondFactorTarget::CampusCard);
            Ok(())
        } else {
            Err(self.record_card_session_error("校园卡服务会话建立状态未确认"))
        }
    }

    async fn establish_learn_runtime(&mut self, user: &UserIdentity) -> Result<(), String> {
        crate::telemetry::timing::phase(crate::telemetry::timing::Phase::ServiceHandoff, async {
            self.apply_reference_academic_stage(user);
            // The aggregate resolver contains both Learn and Registrar clients.
            // Once Learn is rebuilt, an old resolver would retain the previous
            // Learn source/CSRF even if the Registrar session itself remains
            // valid. Clear only that aggregate here; Registrar remains an
            // independently usable service and can rebuild the resolver later.
            self.resolver = None;
            let transport = self.identity.transport().clone();
            let (learn, _handoff_csrf) = match self.ensure_learn_session(&transport, user).await {
                Ok(value) => value,
                Err(error) => {
                    self.invalidate_learn_session();
                    return Err(error);
                }
            };
            let bound_csrf = match self.resolve_semester(user, &learn, &transport).await {
                Ok(csrf) => csrf,
                Err(error) => {
                    self.invalidate_learn_session();
                    return Err(error);
                }
            };

            let learn_only_registrar = match RegistrarClient::from_transport(
                RegistrarClientConfig {
                    user_agent: DEFAULT_USER_AGENT.to_owned(),
                    learn_base_url: LEARN_WEBVPN_BASE_URL.to_owned(),
                    registrar_base_url: REGISTRAR_WEBVPN_BASE_URL.to_owned(),
                    ..RegistrarClientConfig::default()
                },
                transport.clone(),
            ) {
                Ok(registrar) => registrar,
                Err(error) => {
                    self.invalidate_learn_session();
                    return Err(
                        self.record_error(format!("learn source registrar client: {error}"))
                    );
                }
            };

            let source = match self.build_learn_source(learn, learn_only_registrar, bound_csrf) {
                Ok(source) => source,
                Err(error) => {
                    self.invalidate_learn_session();
                    return Err(self.record_error(format!("learn source: {error}")));
                }
            };
            self.learn_source = Some(source);
            Ok(())
        })
        .await
    }

    /// Builds the live Learn-backed source after Learn authentication has
    /// already supplied a service-bound CSRF token.  The Registrar client is
    /// only used as a holder for the shared Cookie transport here; creating
    /// this Learn-only source does not establish a Registrar session.
    fn build_learn_source(
        &self,
        learn: LearnClient,
        registrar: RegistrarClient,
        bound_csrf: BoundCsrfToken,
    ) -> Result<Arc<CampusLiveDataSource>, String> {
        let transport = registrar.transport().clone();
        let mut todo_source = LearnTodoSource::new(
            learn.clone(),
            transport,
            LearnTodoConfig::new(self.semester.clone()).with_language("zh"),
        )
        .map_err(|error| format!("learn todo: {error}"))?;
        todo_source
            .with_csrf(bound_csrf.clone(), "_csrf")
            .map_err(|error| format!("learn todo CSRF: {error}"))?;
        let mut source = CampusLiveDataSource::new(
            learn,
            registrar,
            CampusLiveConfig::new(self.semester.clone(), self.stage),
            Arc::new(todo_source),
        )
        .map_err(|error| format!("campus data: {error}"))?;
        source
            .with_learn_csrf(bound_csrf, "_csrf")
            .map_err(|error| format!("campus data CSRF: {error}"))?;
        Ok(Arc::new(source))
    }

    fn build_full_source(
        &self,
        learn: LearnClient,
        registrar: RegistrarClient,
        bound_csrf: BoundCsrfToken,
    ) -> Result<Arc<CampusLiveDataSource>, String> {
        self.build_learn_source(learn, registrar, bound_csrf)
    }

    async fn establish_registrar_runtime(&mut self, user: &UserIdentity) -> Result<(), String> {
        crate::telemetry::timing::phase(crate::telemetry::timing::Phase::ServiceHandoff, async {
            self.establish_registrar_runtime_at(user, REGISTRAR_WEBVPN_BASE_URL)
                .await
        })
        .await
    }

    async fn establish_registrar_runtime_at(
        &mut self,
        user: &UserIdentity,
        registrar_base: &str,
    ) -> Result<(), String> {
        let registrar_proven = self.service_session_is_proven(ServiceId::Registrar);
        if registrar_proven && !self.service_session_is_proven(ServiceId::Learn) {
            // Registrar grades use its own proven session. The Learn CSRF is
            // needed for rebuilding the combined overview source, so an unavailable Learn service must
            // not make an existing Registrar session fail closed here.
            return Ok(());
        }
        let learn_source = self
            .learn_source
            .clone()
            .ok_or_else(|| self.record_error("学习平台服务会话尚未建立"))?;
        if !self.service_session_is_proven(ServiceId::Learn) {
            return Err(self.record_error("学习平台服务会话尚未建立"));
        }
        let bound_csrf = self
            .coordinator
            .bound_csrf(ServiceId::Learn)
            .ok_or_else(|| self.record_error("学习平台会话缺少 CSRF 信息"))?;
        let learn = learn_source.learn().clone();
        let transport = learn_source.registrar().transport().clone();
        if !registrar_proven {
            // Remove an authenticated-but-unusable Registrar state before a
            // retry. This makes the coordinator and grades adapter move as a
            // unit instead of allowing a stale state to skip the handoff.
            self.invalidate_registrar_session();
        }
        let registrar = RegistrarClient::from_transport(
            RegistrarClientConfig {
                user_agent: DEFAULT_USER_AGENT.to_owned(),
                learn_base_url: LEARN_WEBVPN_BASE_URL.to_owned(),
                registrar_base_url: registrar_base.to_owned(),
                ..RegistrarClientConfig::default()
            },
            transport,
        )
        .map_err(|error| self.record_error(format!("registrar client: {error}")))?;

        let registrar = if registrar_proven {
            registrar
        } else {
            // Registrar accepts campus-local calendar dates. Using UTC here
            // makes the authentication proof query the previous/next day for
            // roughly eight hours around midnight, while the overview itself
            // is keyed by Beijing date.
            let today = campus_date_at(Utc::now());
            let window = CalendarWindow::new(today, today)
                .map_err(|error| self.record_error(format!("registrar calendar: {error}")))?;
            // This runtime uses WebVPN, whose reference flow obtains the
            // academic application ticket from INFO. The separate direct
            // Learn/ALL_ZHJW orchestrator remains available to direct clients;
            // do not consume its ticket first or retry it on this deployment.
            self.establish_registrar_with_stage_detection(user, &registrar, window)
                .await?;
            registrar
        };

        let source = match self.build_full_source(learn, registrar, bound_csrf) {
            Ok(source) => source,
            Err(error) => {
                if !registrar_proven {
                    self.invalidate_registrar_session();
                }
                return Err(self.record_error(error));
            }
        };
        let resolver_source: Arc<dyn crate::services::CampusDataSource> = source.clone();
        self.resolver = Some(CampusOverviewResolver::new(
            resolver_source,
            overview_cache_path_for_account_stage(&self.cache_path, &user.username, self.stage),
            Duration::from_secs(15 * 60),
        ));
        self.grades_source = Some(source);
        Ok(())
    }

    async fn finish_downstream_sessions(&mut self, user: UserIdentity) -> Result<(), String> {
        // Establish Learn first, then attempt the independent Registrar
        // handoff. If Registrar fails, the Learn source remains intact and
        // can be retried without repeating identity authentication.
        self.establish_learn_runtime(&user).await?;
        self.establish_registrar_runtime(&user).await
    }

    /// Resolves the live Learn semester identifier before constructing the
    /// overview source. The current/next endpoint and the role-specific
    /// semester list are both queried through the authenticated Cookie jar;
    /// the current ID must appear in the list before it is accepted. An
    /// explicit caller override is also checked against that same live list,
    /// so a stale hard-coded value cannot silently produce an empty overview.
    async fn resolve_semester(
        &mut self,
        user: &UserIdentity,
        learn: &LearnClient,
        transport: &crate::transport::CampusHttpTransport,
    ) -> Result<BoundCsrfToken, String> {
        // The course-home proof still comes from the current Cookie-aware
        // session, but the slow-changing semester metadata does not need to
        // be fetched again within the six-hour Reference TTL.  This is also
        // important during a short outage: a restored session can continue
        // constructing a source from a validated semester envelope instead of
        // failing merely because the two discovery AJAX routes are down.
        if self.stage_context_available_for_cache() {
            let semester_cache = JsonFileCache::<LearnSemesterCachePayload>::new(
                learn_semester_cache_path_for_account_stage(
                    &self.cache_path,
                    &user.username,
                    self.stage,
                ),
                LEARN_CACHE_SCHEMA_VERSION,
                LEARN_SEMESTER_CACHE_SERVICE,
            );
            if let Ok(Some(envelope)) = semester_cache.read() {
                if learn_semester_cache_payload_is_valid(
                    &envelope.payload,
                    &user.username,
                    self.stage,
                ) && learn_cache_is_fresh(&envelope.payload.generated_at)
                {
                    let selected = if self.semester_config == AUTO_SEMESTER {
                        Some(envelope.payload.semester.as_str())
                    } else {
                        let configured = self.semester_config.trim();
                        envelope
                            .payload
                            .available_semesters
                            .iter()
                            .find(|semester| semester.as_str() == configured)
                            .map(String::as_str)
                    };
                    if let Some(selected) = selected {
                        if learn
                            .course_list_request_plan(selected, Some("zh"), None)
                            .is_ok()
                        {
                            self.semester = selected.to_owned();
                            if selected == envelope.payload.semester {
                                self.semester_first_day = Some(envelope.payload.first_day);
                                self.semester_last_day = Some(envelope.payload.last_day);
                            } else {
                                self.semester_first_day = None;
                                self.semester_last_day = None;
                            }
                            self.semester_schedule_snapshot = None;
                            if let Some(bound_csrf) =
                                self.coordinator.registry().bound_csrf(ServiceId::Learn)
                            {
                                return Ok(bound_csrf);
                            }
                        }
                    }
                }
            }
        }

        let (current, _current_csrf) = learn
            .fetch_current_semester_with_csrf(transport)
            .await
            .map_err(|error| {
                self.invalidate_learn_session();
                self.record_error(format!("learn semester discovery: {error}"))
            })?;
        let (semester_ids, latest_csrf) = learn
            .fetch_semester_ids_with_csrf(transport)
            .await
            .map_err(|error| {
                self.invalidate_learn_session();
                self.record_error(format!("learn semester list: {error}"))
            })?;

        let current_id = current.id.trim();
        if current_id.is_empty()
            || learn
                .course_list_request_plan(current_id, Some("zh"), None)
                .is_err()
            || !semester_ids.iter().any(|value| value == current_id)
        {
            self.invalidate_learn_session();
            return Err(self.record_error("学习平台当前学期响应未通过一致性校验"));
        }

        let current_first_day =
            parse_semester_boundary_date(&current.start_date).ok_or_else(|| {
                self.invalidate_learn_session();
                self.record_error("学习平台学期开始日期未确认")
            })?;
        let current_last_day =
            parse_semester_boundary_date(&current.end_date).ok_or_else(|| {
                self.invalidate_learn_session();
                self.record_error("学习平台学期结束日期未确认")
            })?;
        if current_first_day > current_last_day {
            self.invalidate_learn_session();
            return Err(self.record_error("学习平台学期日期范围无效"));
        }

        let selected = if self.semester_config == AUTO_SEMESTER {
            current_id
        } else {
            let configured = self.semester_config.trim();
            if !semester_ids.iter().any(|value| value == configured)
                || learn
                    .course_list_request_plan(configured, Some("zh"), None)
                    .is_err()
            {
                self.invalidate_learn_session();
                return Err(self.record_error("配置的学期不在学习平台当前可用学期列表中"));
            }
            configured
        };

        self.semester = selected.to_owned();
        if selected == current_id {
            self.semester_first_day = Some(current_first_day);
            self.semester_last_day = Some(current_last_day);
        } else {
            // The current Learn endpoint provides dates for the current
            // semester only. A configured historical id remains valid for
            // existing course reads, but the complete-calendar operation must
            // fail closed until that semester's own date evidence is added.
            self.semester_first_day = None;
            self.semester_last_day = None;
        }
        self.semester_schedule_snapshot = None;
        if self.stage_context_available_for_cache() {
            let payload = LearnSemesterCachePayload {
                account_scope: cache_account_scope(&user.username),
                semester: current_id.to_owned(),
                stage: self.stage,
                first_day: current_first_day,
                last_day: current_last_day,
                available_semesters: semester_ids.clone(),
                generated_at: Utc::now(),
            };
            if learn_semester_cache_payload_is_valid(&payload, &user.username, self.stage) {
                let cache = JsonFileCache::<LearnSemesterCachePayload>::new(
                    learn_semester_cache_path_for_account_stage(
                        &self.cache_path,
                        &user.username,
                        self.stage,
                    ),
                    LEARN_CACHE_SCHEMA_VERSION,
                    LEARN_SEMESTER_CACHE_SERVICE,
                );
                if let Err(error) = cache.write(&payload) {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "learn_semester_cache_write_failed",
                        reason = "storage_io",
                        error = %error
                    );
                }
            }
        }
        let bound_csrf = self
            .coordinator
            .registry()
            .bind_csrf(ServiceId::Learn, latest_csrf);
        self.coordinator
            .refresh_authenticated_csrf(ServiceId::Learn, bound_csrf.clone())
            .map_err(|error| {
                self.invalidate_learn_session();
                self.record_error(format!("learn CSRF refresh: {error}"))
            })?;
        Ok(bound_csrf)
    }

    async fn fetch_live_learn_course_records(
        &self,
        source: &CampusLiveDataSource,
    ) -> Result<Vec<LearnCourseRecord>, crate::error::ServiceError> {
        source.list_learn_course_records().await
    }

    fn remember_news_links(&mut self, page: &NewsPage) -> Result<(), String> {
        let user = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .map(|u| u.username);
        self.remember_info_news_link_pairs(
            page.items
                .iter()
                .map(|item| (item.id.clone(), item.link.as_str().to_owned())),
            user,
        )
    }

    fn remember_cached_news_links(
        &mut self,
        payload: &InfoNewsPageCachePayload,
        username: &str,
    ) -> Result<(), String> {
        self.remember_info_news_link_pairs(
            payload
                .items
                .iter()
                .map(|item| (item.id.clone(), item.link.clone())),
            Some(username.to_owned()),
        )
    }

    /// Discover a real seat section from the verified library -> floor ->
    /// date-specific section tree. Keep the provenance in THIS runtime so the
    /// subsequent areadays guard does not reject our own confirmed selector.
    async fn discover_library_sample_section(
        &mut self,
        libraries: &[crate::library_read::LibraryAreaDto],
        day: &str,
    ) -> Result<Option<u64>, String> {
        if !self.service_session_is_proven(ServiceId::Library) {
            return self.fail("图书馆服务会话未建立");
        }
        // The reference walks library -> floors -> date-specific sections with
        // no request cap and only stops early when it has a usable section.  A
        // budget smaller than one full walk therefore fails a read the
        // reference completes.  The bound below still exists so one call cannot
        // walk the service without limit, but it covers the widest walk this
        // function can declare (10 libraries x 8 floors) plus the headroom the
        // reference relies on.
        let mut requests_left = 96usize;
        for library in libraries
            .iter()
            .filter(|node| node.is_valid != Some(false))
            .take(10)
        {
            if !self.library_section_ids.contains(&library.id) {
                return Err(self.record_business_failure(
                    "library",
                    "library_read",
                    "library_section_unconfirmed",
                ));
            }
            if requests_left == 0 {
                return Err(self.record_business_failure(
                    "library",
                    "library_read",
                    "library_sample_budget_exhausted",
                ));
            }
            requests_left -= 1;
            let floors = self
                .library_adapter
                .as_ref()
                .ok_or("library_adapter_missing")?
                .read_area_children(library.id)
                .await;
            let mut floors = self.accept_library_discovery(floors)?;
            floors.areas.sort_by_key(|area| area.id);
            self.library_floor_ids.extend(
                floors
                    .areas
                    .iter()
                    .filter(|area| area.id > 0)
                    .map(|area| area.id),
            );
            self.extend_library_section_ids(&floors.areas);
            for floor in floors
                .areas
                .iter()
                .filter(|node| node.is_valid != Some(false))
                .take(8)
            {
                if requests_left == 0 {
                    return Err(self.record_business_failure(
                        "library",
                        "library_read",
                        "library_sample_budget_exhausted",
                    ));
                }
                requests_left -= 1;
                let sections = self
                    .library_adapter
                    .as_ref()
                    .ok_or("library_adapter_missing")?
                    .read_area_for_day(floor.id, day)
                    .await;
                let mut sections = self.accept_library_discovery(sections)?;
                sections.areas.sort_by_key(|area| area.id);
                self.library_seat_section_ids.extend(
                    sections
                        .areas
                        .iter()
                        .filter(|area| area.id > 0)
                        .map(|area| area.id),
                );
                self.extend_library_section_ids(&sections.areas);
                if let Some(section) = sections
                    .areas
                    .iter()
                    .find(|node| node.is_valid != Some(false))
                {
                    return Ok(Some(section.id));
                }
            }
        }
        Ok(None)
    }

    fn accept_library_discovery(
        &mut self,
        result: Result<
            crate::library_read::LibraryAreaTreeDto,
            crate::library_read::LibraryAdapterError,
        >,
    ) -> Result<crate::library_read::LibraryAreaTreeDto, String> {
        result.map_err(|error| {
            if error.is_session_expired() {
                self.invalidate_service_session(ServiceId::Library);
            }
            self.record_business_failure("library", "library_read", error.diagnostic_code())
        })
    }

    fn extend_library_section_ids(&mut self, areas: &[crate::library_read::LibraryAreaDto]) {
        fn visit(areas: &[crate::library_read::LibraryAreaDto], ids: &mut HashSet<u64>) {
            for area in areas {
                if area.id > 0 && area.is_valid != Some(false) {
                    ids.insert(area.id);
                    visit(&area.child_areas, ids);
                }
            }
        }
        visit(areas, &mut self.library_section_ids);
    }

    fn remember_library_section_ids(&mut self, areas: &[crate::library_read::LibraryAreaDto]) {
        fn visit(areas: &[crate::library_read::LibraryAreaDto], ids: &mut HashSet<u64>) {
            for area in areas {
                if area.id > 0 {
                    ids.insert(area.id);
                }
                visit(&area.child_areas, ids);
            }
        }
        self.library_section_ids.clear();
        self.library_root_ids = areas
            .iter()
            .filter(|area| area.id > 0)
            .map(|area| area.id)
            .collect();
        self.library_floor_ids.clear();
        self.library_seat_section_ids.clear();
        visit(areas, &mut self.library_section_ids);
    }

    fn remember_info_news_link_pairs(
        &mut self,
        pairs: impl Iterator<Item = (String, String)>,
        user: Option<String>,
    ) -> Result<(), String> {
        let mut links = HashMap::new();
        for (id, link) in pairs {
            if links
                .insert(id, link.clone())
                .is_some_and(|previous| previous != link)
            {
                self.invalidate_info_news_links();
                return Err(self.record_business_failure(
                    "info",
                    "info_detail",
                    "info_news_link_conflict",
                ));
            }
        }
        if links.len() > 512 {
            self.invalidate_info_news_links();
            return Err(self.record_business_failure(
                "info",
                "info_detail",
                "info_news_link_limit",
            ));
        }
        let owner_changed = self.info_news_link_owner != user;
        let capacity_reached = self.info_news_links.len() + links.len() > 512;
        let remapped = links
            .iter()
            .any(|(id, link)| self.info_news_links.get(id).is_some_and(|old| old != link));
        if owner_changed || capacity_reached || remapped {
            self.info_news_links.clear();
            self.bump_info_news_link_generation();
        }
        self.info_news_link_owner = user;
        self.info_news_links.extend(links);
        Ok(())
    }

    fn bump_info_news_link_generation(&mut self) {
        self.info_news_link_generation = self.info_news_link_generation.wrapping_add(1);
    }

    fn invalidate_info_news_links(&mut self) {
        self.info_news_links.clear();
        self.info_news_link_owner = None;
        self.bump_info_news_link_generation();
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn info_news_link_generation(&self) -> u64 {
        self.info_news_link_generation
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn info_news_subscription_reference_is_current(&self, selector: &str) -> bool {
        let identity = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        let Some(user) = identity.user.as_ref() else {
            return false;
        };
        selected_info_subscription_rule(
            self.info_subscription_owner.as_deref(),
            self.info_subscription_at,
            &self.info_subscription_selectors,
            &user.username,
            selector,
        )
        .is_some()
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn info_news_link_snapshot_is_current(&mut self, generation: u64) -> bool {
        let owner_matches = self
            .cache_user_for_read()
            .ok()
            .flatten()
            .is_some_and(|user| self.info_news_link_owner.as_deref() == Some(&user.username));
        if !owner_matches && self.info_news_link_owner.is_some() {
            self.invalidate_info_news_links();
        }
        generation == self.info_news_link_generation
            && owner_matches
            && self.info_news_link_owner.is_some()
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn info_news_article_reference_is_current(
        &self,
        generation: u64,
        article_id: &str,
    ) -> bool {
        generation == self.info_news_link_generation
            && !article_id.is_empty()
            && self.info_news_link_owner.is_some()
            && self.info_news_links.contains_key(article_id)
    }

    fn invalidate_academic_sessions(&mut self) {
        self.invalidate_learn_session();
        self.invalidate_registrar_session();
    }

    /// Drops only the Learn proof and the aggregate resolver.  Registrar is a
    /// separate handoff: an expired Learn request must not erase a registrar
    /// session that has already been proved and can still serve grades.
    fn invalidate_learn_session(&mut self) {
        self.invalidate_pending_business_recovery(ServiceId::Learn);
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Learn)
            .state
            != ServiceSessionState::Anonymous
        {
            let _ = self.coordinator.logout(ServiceId::Learn);
        }
        self.resolver = None;
        self.learn_source = None;
        self.semester = self.semester_config.clone();
        self.semester_first_day = None;
        self.semester_last_day = None;
        self.semester_schedule_snapshot = None;
        self.learn_course_ids.clear();
        self.learn_course_records = None;
        self.learn_homework.clear();
    }

    /// Drops only the Registrar proof and the aggregate resolver.  A failed
    /// Registrar request must leave the independently verified Learn source
    /// available for courses and announcements.
    fn invalidate_registrar_session(&mut self) {
        self.invalidate_pending_business_recovery(ServiceId::Registrar);
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Registrar)
            .state
            != ServiceSessionState::Anonymous
        {
            let _ = self.coordinator.logout(ServiceId::Registrar);
        }
        self.resolver = None;
        self.grades_source = None;
        self.semester_schedule_snapshot = None;
    }

    /// Removes a service from the advertised usable set after a live action
    /// proves that its adapter/session is no longer trustworthy. The next
    /// explicit service-session action must perform the handoff again.
    fn invalidate_service_session(&mut self, service: ServiceId) {
        self.invalidate_pending_business_recovery(service);
        match service {
            ServiceId::Learn => {
                self.invalidate_learn_session();
                return;
            }
            ServiceId::Registrar => {
                self.invalidate_registrar_session();
                return;
            }
            _ => {}
        }

        if self.coordinator.registry().snapshot_for(service).state != ServiceSessionState::Anonymous
        {
            let _ = self.coordinator.logout(service);
        }
        match service {
            ServiceId::Identity => {
                self.identity
                    .transport()
                    .disable_cookie_snapshot_persistence();
            }
            ServiceId::Info => {
                self.info_adapter = None;
                self.info_roaming_url = None;
                self.thos.invalidate_snapshot();
                self.invalidate_info_news_links();
                self.info_subscription_selectors.clear();
                self.info_subscription_owner = None;
                self.info_subscription_at = None;
                self.info_news_dispatched_subscriptions.clear();
                self.info_news_favorite_write_epoch = None;
                self.invalidate_classroom_session();
                self.invalidate_electricity_session();
                self.invalidate_physical_exam_session();
                self.invalidate_program_session();
                self.invalidate_assessment_session();
                self.invalidate_invoice_session();
                self.invalidate_bank_payment_session();
                self.invalidate_graduate_income_session();
                self.invalidate_reserves_session();
                self.invalidate_library_room_session();
            }
            ServiceId::Library => {
                self.library_adapter = None;
                self.library_area_tree_prefetch = None;
                self.library_root_ids.clear();
                self.library_floor_ids.clear();
                self.library_seat_section_ids.clear();
                self.library_confirmed_seat_windows.clear();
                self.library_confirmed_seats.clear();
                self.library_section_ids.clear();
            }
            ServiceId::CampusCard => self.card_session = None,
            ServiceId::Usereg => {
                self.usereg_adapter = None;
                self.usereg_pending = None;
                self.usereg_resume_allowed = false;
                self.clear_usereg_device_targets();
            }
            ServiceId::Learn | ServiceId::Registrar => {}
        }
    }

    fn invalidate_classroom_session(&mut self) {
        self.classroom_adapter = None;
        self.classroom_buildings = None;
    }

    fn ensure_classroom_directory_matches_cached(&mut self) -> Result<(), String> {
        let Some(cached) = self.classroom_cached_directory.as_ref() else {
            return self.fail("请先刷新教室楼栋列表");
        };
        let Some(live) = self.classroom_buildings.as_ref() else {
            return self.fail("教室服务会话未建立");
        };
        let matches = cached.len() == live.buildings.len()
            && cached.iter().zip(&live.buildings).all(|(cached, live)| {
                cached.name == live.name && cached.week_number == live.week_number
            });
        if !matches {
            return self.fail("楼栋列表已更新，请先刷新楼栋列表");
        }
        Ok(())
    }

    fn invalidate_electricity_session(&mut self) {
        self.electricity_adapter = None;
        self.electricity_proof = None;
        self.electricity_remainder_prefetch = None;
    }

    fn invalidate_physical_exam_session(&mut self) {
        self.physical_exam_adapter = None;
        self.physical_exam_proof = None;
    }

    fn invalidate_program_session(&mut self) {
        self.program_adapter = None;
        self.program_proof = None;
    }

    fn invalidate_assessment_session(&mut self) {
        // Dropping the adapter also drops its route table, so every reference
        // handed out by the previous list read stops resolving; dropping the
        // pending form keeps a submission from being built out of a page whose
        // session no longer exists.
        self.assessment_adapter = None;
        self.assessment_proof = None;
        self.pending_assessment_form = None;
    }

    fn invalidate_invoice_session(&mut self) {
        // Dropping the adapter also drops the document identifiers of the last
        // list read, so a reference handed out earlier stops resolving instead
        // of addressing a document in a session that no longer exists.
        self.invoice_adapter = None;
        self.invoice_proof = None;
    }

    fn invalidate_bank_payment_session(&mut self) {
        // Dropping the adapter drops the year set the service offered with it,
        // so a later read cannot name a year a superseded session learned.
        self.bank_payment_adapter = None;
        self.bank_payment_proof = None;
    }

    fn invalidate_graduate_income_session(&mut self) {
        self.graduate_income_adapter = None;
        self.graduate_income_proof = None;
    }

    fn invalidate_sports_session(&mut self) {
        self.sports_adapter = None;
        self.sports_proof = None;
        // Dropping the adapter also drops everything the last venue read minted,
        // so a selector handed out earlier stops resolving instead of addressing
        // a slot or a reservation in a session that no longer exists.
        self.sports_slot_selectors.clear();
        self.sports_slot_owner = None;
        self.sports_slot_at = None;
        self.sports_reservation_selectors.clear();
        self.sports_reservation_owner = None;
        self.sports_reservation_at = None;
        self.sports_confirmed_phone = None;
    }

    /// Retains the slots of the venue read that just succeeded.
    ///
    /// Only slots the service itself offers for online booking, and only ones
    /// that came with a booking hash, become bookable: a slot without a hash
    /// cannot be ordered, so handing out a selector for it would only produce a
    /// refusal later.  Everything the order body needs is copied here from the
    /// same read, so the venue's own booking hash reaches exactly one request
    /// body and never a caller, a DTO or a log line.  The phone number is the
    /// venue's own report of the account's configured number; `None` means the
    /// service answered that there is none, and a caller must not be able to
    /// substitute one of its own.
    fn confirm_sports_slots(&mut self, resources: &mut SportsResources, user: &UserIdentity) {
        let mut selectors = HashMap::new();
        for slot in resources.data.iter_mut() {
            if !slot.can_net_book || slot.res_hash.is_empty() {
                slot.selector = None;
                continue;
            }
            let selector = Uuid::new_v4().simple().to_string();
            selectors.insert(
                selector.clone(),
                ConfirmedSportsSlot {
                    res_hash: slot.res_hash.clone(),
                    cost: slot.cost.clone(),
                    gym_id: slot.gym_id.clone(),
                    item_id: slot.item_id.clone(),
                    date: slot.date.clone(),
                },
            );
            slot.selector = Some(selector);
        }
        self.sports_slot_selectors = selectors;
        self.sports_slot_owner = Some(user.username.clone());
        self.sports_slot_at = Some(std::time::Instant::now());
        self.sports_confirmed_phone = resources.phone.clone();
    }

    /// Retains the reservation rows of the read that just succeeded, and stamps
    /// each cancellable row with the selector that names it back.
    ///
    /// Only rows the service itself offered a withdrawal for carry a selector:
    /// a row without a booking identifier cannot be withdrawn, and the absence
    /// of a selector is the service's own statement about that row rather than a
    /// missing row.  The service's identifier stays here; a caller names the
    /// selector this Runtime minted for the same account and this same read.
    fn confirm_sports_reservations(
        &mut self,
        records: &mut [SportsReservationRecord],
        user: &UserIdentity,
    ) {
        let mut selectors = HashMap::new();
        for record in records.iter_mut() {
            record.selector = record.book_id.as_ref().map(|book_id| {
                let selector = Uuid::new_v4().simple().to_string();
                selectors.insert(selector.clone(), book_id.clone());
                selector
            });
        }
        self.sports_reservation_selectors = selectors;
        self.sports_reservation_owner = Some(user.username.clone());
        self.sports_reservation_at = Some(std::time::Instant::now());
    }

    fn invalidate_reserves_session(&mut self) {
        // Dropping the adapter also drops the book identifiers of the last
        // accepted search, so a reference handed out earlier stops resolving
        // instead of addressing a book in a session that no longer exists.
        self.reserves_adapter = None;
        self.reserves_proof = None;
    }

    fn invalidate_library_room_session(&mut self) {
        self.library_room_adapter = None;
        self.library_room_proof = None;
        self.library_room_account_pid = None;
    }

    fn reserves_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .reserves_adapter
                .as_ref()
                .zip(self.reserves_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn library_room_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Identity)
            && self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
                .as_ref()
                .is_some_and(|user| {
                    self.library_room_account_pid.as_deref() == Some(user.username.as_str())
                })
            && self
                .library_room_adapter
                .as_ref()
                .zip(self.library_room_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn sports_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .sports_adapter
                .as_ref()
                .zip(self.sports_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn classroom_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self.classroom_adapter.is_some()
            && self.classroom_buildings.is_some()
    }

    fn electricity_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .electricity_adapter
                .as_ref()
                .zip(self.electricity_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn physical_exam_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .physical_exam_adapter
                .as_ref()
                .zip(self.physical_exam_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn program_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .program_adapter
                .as_ref()
                .zip(self.program_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn assessment_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .assessment_adapter
                .as_ref()
                .zip(self.assessment_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn invoice_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .invoice_adapter
                .as_ref()
                .zip(self.invoice_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn bank_payment_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .bank_payment_adapter
                .as_ref()
                .zip(self.bank_payment_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn graduate_income_service_is_proven(&self) -> bool {
        self.service_session_is_proven(ServiceId::Info)
            && self
                .graduate_income_adapter
                .as_ref()
                .zip(self.graduate_income_proof.as_ref())
                .is_some_and(|(adapter, proof)| adapter.business_proof_matches(proof))
    }

    fn service_session_is_proven(&self, service: ServiceId) -> bool {
        if self.persist_sessions
            && self
                .recovery_lease
                .as_ref()
                .is_some_and(|lease| !lease.is_current())
        {
            return false;
        }
        // A Cookie snapshot restored at process start is only a resume
        // candidate.  Until the current portal/account proof completes, it
        // must not authorize any live request or downstream handoff.
        if service == ServiceId::Identity && self.restored_session {
            return false;
        }
        let snapshot = self.coordinator.registry().snapshot_for(service);
        if snapshot.state != ServiceSessionState::Authenticated
            || snapshot.user.is_none()
            || snapshot
                .expires_at
                .is_some_and(|expires_at| expires_at <= Utc::now())
        {
            return false;
        }
        let identity_bound = matches!(
            service,
            ServiceId::Learn
                | ServiceId::Registrar
                | ServiceId::Info
                | ServiceId::Library
                | ServiceId::CampusCard
        );
        if identity_bound {
            let identity = self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity);
            if identity.state != ServiceSessionState::Authenticated
                || identity.user.is_none()
                || identity.user != snapshot.user
                || identity
                    .expires_at
                    .is_some_and(|expires_at| expires_at <= Utc::now())
            {
                return false;
            }
        }
        match service {
            ServiceId::Identity => true,
            ServiceId::Learn => snapshot.has_csrf && self.learn_source.is_some(),
            ServiceId::Registrar => self.grades_source.is_some(),
            ServiceId::Info => self.info_adapter.is_some() && self.info_roaming_url.is_some(),
            ServiceId::Library => self.library_adapter.is_some(),
            ServiceId::CampusCard => {
                self.card_client.is_some()
                    && self
                        .card_session
                        .as_ref()
                        .is_some_and(CampusCardSession::is_authenticated)
            }
            ServiceId::Usereg => self.usereg_adapter.is_some(),
        }
    }

    async fn ensure_learn_session(
        &mut self,
        transport: &crate::transport::CampusHttpTransport,
        user: &UserIdentity,
    ) -> Result<(LearnClient, BoundCsrfToken), String> {
        let learn_config = match LearnClientConfig::new(LEARN_WEBVPN_BASE_URL, CourseRole::Student)
        {
            Ok(config) => config,
            Err(error) => {
                self.invalidate_learn_session();
                return Err(self.record_error(format!("learn client: {error}")));
            }
        };
        self.ensure_learn_session_with_client(transport, user, LearnClient::new(learn_config))
            .await
    }

    // Shared production path with an explicit client enables a complete
    // local handoff test without changing any production URL or bridge API.
    async fn ensure_learn_session_with_client(
        &mut self,
        transport: &crate::transport::CampusHttpTransport,
        user: &UserIdentity,
        mut learn: LearnClient,
    ) -> Result<(LearnClient, BoundCsrfToken), String> {
        let learn_state = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Learn)
            .state;
        if learn_state == ServiceSessionState::Authenticated
            && self.service_session_is_proven(ServiceId::Learn)
        {
            let current_user = self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Learn)
                .user;
            if current_user.as_ref() != Some(user) {
                self.invalidate_learn_session();
                return Err(self.record_error("学习平台服务会话不属于当前统一认证用户"));
            }
            if let Some(csrf) = self.coordinator.registry().bound_csrf(ServiceId::Learn) {
                return Ok((learn, csrf));
            }
            self.invalidate_learn_session();
            return Err(self.record_business_failure(
                "learn",
                "learn_course_home",
                "learn_home_csrf_missing",
            ));
        }
        if learn_state != ServiceSessionState::Anonymous {
            // A previous failed attempt may have left an expired or pending
            // state behind. Clear it before beginning a retry so the state
            // machine cannot reject the new handoff or retain stale proof.
            self.invalidate_learn_session();
        }

        if let Err(error) = self.coordinator.begin_authentication(ServiceId::Learn) {
            self.invalidate_learn_session();
            return Err(self.record_error(format!("learn session: {error}")));
        }
        // Claim the identity ticket immediately before the first Learn
        // request. The registry removes it before I/O and never restores it;
        // every retry therefore falls through to the shared-cookie handoff.
        let mut home_is_response = false;
        let roaming_result = match self.coordinator.claim_ticket(ServiceId::Identity) {
            Some(identity_ticket) => {
                learn
                    .execute_roaming(transport, identity_ticket.as_str())
                    .await
            }
            None => {
                // Primary Identity logged into WebVPN, not the Learn target.
                // THUInfo default roam obtains and consumes a Learn entry via
                // INFO; a bare roaming_entry GET is not an SSO credential.
                if let Err(error) = self.ensure_info_session(user).await {
                    self.invalidate_learn_session();
                    return Err(error);
                }
                let result = match self.info_adapter.as_ref() {
                    Some(info) => {
                        info.additional_roaming("3E401364BDD7AEA7EBF1EDE3F15ED4B7")
                            .await
                    }
                    None => return self.fail("INFO 服务会话尚未建立"),
                };
                if let Err(error) = result {
                    self.invalidate_learn_session();
                    return Err(self.record_business_failure(
                        "learn",
                        "learn_target_handoff",
                        info_failure_code(&error),
                    ));
                }
                home_is_response = true;
                learn.execute_reference_course_home(transport).await
            }
        };
        let roaming = match roaming_result {
            Ok(response) => response,
            Err(error) => {
                self.invalidate_learn_session();
                return Err(self.record_business_failure(
                    "learn",
                    "learn_course_home",
                    learn_failure_code(&error),
                ));
            }
        };
        let mut mapped = match learn.map_http_response(&roaming) {
            Ok(mapped) => mapped,
            Err(error) => {
                self.invalidate_learn_session();
                return Err(self.record_business_failure(
                    "learn",
                    "learn_course_home",
                    learn_failure_code(&error),
                ));
            }
        };
        // The roaming page is only a handoff response.  It may itself contain
        // a CSRF-looking link, but that is not sufficient proof that the
        // Cookie jar can open the authenticated Learn landing page.  Always
        // fetch the role-specific course home before promoting the service,
        // matching LearnSessionOrchestrator's proof boundary.
        if roaming.status == reqwest::StatusCode::OK && !home_is_response {
            let home = match learn.execute_reference_course_home(transport).await {
                Ok(response) => response,
                Err(error) => {
                    self.invalidate_learn_session();
                    return Err(self.record_business_failure(
                        "learn",
                        "learn_course_home",
                        learn_failure_code(&error),
                    ));
                }
            };
            mapped = match learn.map_http_response(&home) {
                Ok(mapped) => mapped,
                Err(error) => {
                    self.invalidate_learn_session();
                    return Err(self.record_business_failure(
                        "learn",
                        "learn_course_home",
                        learn_failure_code(&error),
                    ));
                }
            };
            if home.status != reqwest::StatusCode::OK {
                self.invalidate_learn_session();
                return Err(self.record_business_failure(
                    "learn",
                    "learn_course_home",
                    "learn_home_http",
                ));
            }
        }
        if roaming.status != reqwest::StatusCode::OK
            || !matches!(
                mapped.classification,
                LearnPageClassification::Authenticated
            )
        {
            self.invalidate_learn_session();
            let reason = if roaming.status != reqwest::StatusCode::OK {
                "learn_home_http"
            } else if matches!(
                mapped.classification,
                LearnPageClassification::LoginExpired(_)
            ) {
                "learn_auth_required"
            } else {
                "learn_home_proof_missing"
            };
            return Err(self.record_business_failure("learn", "learn_course_home", reason));
        }
        let csrf = match mapped.csrf {
            Some(csrf) => csrf.token,
            None => {
                self.invalidate_learn_session();
                return Err(self.record_business_failure(
                    "learn",
                    "learn_course_home",
                    "learn_home_csrf_missing",
                ));
            }
        };
        let bound_csrf = self
            .coordinator
            .registry()
            .bind_csrf(ServiceId::Learn, csrf);
        if let Err(error) = self.coordinator.mark_authenticated(
            ServiceId::Learn,
            user.clone(),
            None,
            Some(bound_csrf.clone()),
            None,
        ) {
            self.invalidate_learn_session();
            return Err(self.record_error(format!("learn session: {error}")));
        }
        Ok((learn, bound_csrf))
    }

    fn fail<T>(&mut self, message: &str) -> Result<T, String> {
        self.last_error = Some(message.to_owned());
        Err(message.to_owned())
    }

    fn record_business_failure(
        &mut self,
        service: &'static str,
        stage: &'static str,
        reason: &'static str,
    ) -> String {
        if service == "info" {
            self.last_info_failure_code = Some(reason);
        }
        if service == "library" {
            self.last_library_failure_code = Some(reason);
        }
        if service == "campus_card" {
            self.last_campus_card_failure_code = Some(reason);
        }
        if service == "dorm_password" {
            self.last_dorm_password_failure_code = Some(reason);
        }
        tracing::warn!(target:"thukit::api",event="business_read_failure",service,business_stage=stage,reason);
        let message = format!("服务读取未确认（{reason}），详情见脱敏日志");
        self.last_error = Some(message.clone());
        message
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn clear_info_failure_code(&mut self) {
        self.last_info_failure_code = None;
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn last_info_failure_code(&self) -> Option<&'static str> {
        self.last_info_failure_code
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn clear_campus_card_failure_code(&mut self) {
        self.last_campus_card_failure_code = None;
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn last_campus_card_failure_code(&self) -> Option<&'static str> {
        self.last_campus_card_failure_code
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn clear_dorm_password_failure_code(&mut self) {
        self.last_dorm_password_failure_code = None;
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn last_dorm_password_failure_code(&self) -> Option<&'static str> {
        self.last_dorm_password_failure_code
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn clear_library_failure_code(&mut self) {
        self.last_library_failure_code = None;
    }

    fn record_usereg_failure(
        &mut self,
        stage: &'static str,
        error: &crate::usereg_adapter::UseregAdapterError,
    ) -> String {
        let reason = error.diagnostic_code();
        self.last_usereg_failure_code = Some(reason);
        tracing::warn!(target:"thukit::api",event="business_read_failure",service="usereg",business_stage=stage,reason);
        let description = match reason {
            "usereg_session_expired" => "网络自助登录已失效，请补充验证码",
            "usereg_account_mismatch" => "网络自助账号与已保存的账号不一致，请重新登录网络自助",
            "usereg_access_session_expired" => "校园服务通道恢复未完成，请重试",
            "usereg_transport" => "网络自助连接失败，请检查网络后重试",
            "usereg_rate_limited" => "网络自助请求过于频繁，请稍后重试",
            "usereg_http_unavailable" => "网络自助服务器返回异常，请稍后重试",
            "usereg_http_auth_rejected" | "usereg_http_rejected" => "网络自助请求被拒绝，请重试",
            _ => "网络自助响应无法确认，请重试",
        };
        let message = format!("{description}（{reason}）");
        self.last_error = Some(message.clone());
        message
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn clear_usereg_failure_code(&mut self) {
        self.last_usereg_failure_code = None;
    }

    #[cfg_attr(feature = "ffi-bridge", frb(ignore))]
    pub(crate) fn last_usereg_failure_code(&self) -> Option<&'static str> {
        self.last_usereg_failure_code
    }

    /// The evaluation service's own business state from the last list read.
    /// It is kept separately from [`CampusRuntime::last_error`] so the SDK can
    /// distinguish "the window is closed" from "the read failed" without
    /// inspecting any message text.
    pub(crate) fn last_assessment_failure_code(&self) -> Option<&'static str> {
        self.last_assessment_failure_code
    }

    /// The invoice service's own failure code from the last read.  It lets the
    /// SDK distinguish an unauthenticated session from an unexpected
    /// deployment without inspecting any message text.
    pub(crate) fn last_invoice_failure_code(&self) -> Option<&'static str> {
        self.last_invoice_failure_code
    }

    /// The payroll service's own failure code from the last read.
    pub(crate) fn last_bank_payment_failure_code(&self) -> Option<&'static str> {
        self.last_bank_payment_failure_code
    }

    /// The graduate-income service's own failure code from the last read.
    pub(crate) fn last_graduate_income_failure_code(&self) -> Option<&'static str> {
        self.last_graduate_income_failure_code
    }

    /// The course-score query's own failure code from the last read.
    pub(crate) fn last_course_score_failure_code(&self) -> Option<&'static str> {
        self.last_course_score_failure_code
    }

    /// The sports venue's own failure code from the last read.
    pub(crate) fn last_sports_failure_code(&self) -> Option<&'static str> {
        self.last_sports_failure_code
    }

    /// Clears the venue's recorded failure code.
    ///
    /// A caller about to attempt a venue state change clears what the *last*
    /// read recorded, so a failure it then observes came from its own request
    /// rather than from an earlier read that happened to leave a code behind.
    pub(crate) fn clear_sports_failure_code(&mut self) {
        self.last_sports_failure_code = None;
    }

    /// The course-reserve catalogue's own failure code from the last read.
    ///
    /// It exists so a page that did not carry the service's result counter is
    /// reported as a parse failure rather than as an empty catalogue.
    pub(crate) fn last_reserves_failure_code(&self) -> Option<&'static str> {
        self.last_reserves_failure_code
    }

    /// The study-room application's own failure code from the last read.
    ///
    /// It exists so the SDK can map a refusal or a changed deployment to its own
    /// code instead of reading the recorded message, which is what keeps a
    /// response that failed to parse from ever reading as an empty catalogue.
    pub(crate) fn last_library_room_failure_code(&self) -> Option<&'static str> {
        self.last_library_room_failure_code
    }

    /// The library booking boundary's own failure code from the last action.
    ///
    /// It exists so the SDK can map a refused or unconfirmed write to its own
    /// code instead of reading the recorded message, which is what keeps an
    /// unknown outcome from ever reading as a retryable read failure.
    pub(crate) fn last_library_failure_code(&self) -> Option<&'static str> {
        self.last_library_failure_code
    }

    fn record_error(&mut self, error: impl std::fmt::Display) -> String {
        let message = public_error(error.to_string());
        self.last_error = Some(message.clone());
        message
    }

    /// Records a failure before Identity has been proven.
    ///
    /// A failed network/bootstrap/parser/handoff request is not evidence that
    /// the saved password is wrong. Keep the explicit private-vault opt-in
    /// intact so a later, independently triggered recovery can still use it.
    /// Only the typed `IdentitySessionError::LoginFailed` path below is
    /// allowed to revoke a saved credential.
    fn record_primary_auth_error(&mut self, error: impl std::fmt::Display) -> String {
        self.primary_password = None;
        self.record_error(error)
    }

    /// Classifies a primary identity response before converting it to the
    /// public error string. The identity parser marks a credential as
    /// rejected only when the returned page contains explicit credential
    /// failure evidence; generic failures, captcha pages, HTTP failures,
    /// transport failures, and ambiguous handoffs remain recoverable.
    fn record_identity_session_error(&mut self, error: IdentitySessionError) -> String {
        let reason = match &error {
            IdentitySessionError::MissingAnchorTicket => "missing_anchor_ticket",
            IdentitySessionError::InvalidAnchorTicket => "unproven_handoff",
            IdentitySessionError::LoginPageReturned => "login_page",
            IdentitySessionError::UnexpectedOrigin => "unexpected_origin",
            IdentitySessionError::InvalidationMarked => "invalidation_marked",
            IdentitySessionError::HttpStatus { .. } => "http_status",
            IdentitySessionError::LoginFailed {
                reason: LoginFailureReason::InvalidCredentials,
            } => "credentials_rejected",
            IdentitySessionError::LoginFailed { .. } => "identity_login_rejected",
            IdentitySessionError::Execution(_) => "identity_network",
            _ => "identity_handoff_unconfirmed",
        };
        tracing::warn!(target: "thukit::auth", event = "identity_handoff", reason);
        let credentials_are_explicitly_rejected = matches!(
            &error,
            IdentitySessionError::LoginFailed {
                reason: LoginFailureReason::InvalidCredentials
            }
        );
        if credentials_are_explicitly_rejected {
            self.credentials_persisted = false;
            if let Some(username) = self.credential_username.take() {
                // An explicit user-visible credential rejection is the only
                // primary-auth failure that revokes this account's opt-in
                // private record. Failure to remove it is intentionally
                // visible as a storage warning rather than silently claimed.
                if self
                    .clear_credential_for_current_authority(&username)
                    .is_err()
                {
                    self.credential_storage_warning =
                        Some("THUdo 私有凭证库暂时不可用，无法确认已清理失效凭证".to_owned());
                    if self.persist_sessions {
                        let _ = crate::session_persistence::revoke_authority(
                            &self.persistence_root,
                            self.recovery_lease.as_ref(),
                            None,
                        );
                    }
                } else if let Some(metadata) = self
                    .resume_account_metadata
                    .as_ref()
                    .filter(|metadata| metadata.username == username && metadata.credentials_saved)
                    .cloned()
                {
                    // Keep the account cache shell, but revoke the durable
                    // recovery locator too. Otherwise a later process would
                    // repeatedly try a record that an explicit login already
                    // proved invalid.
                    let metadata = metadata.with_credentials_saved(false);
                    if self.persist_sessions
                        && self
                            .recovery_lease
                            .as_ref()
                            .ok_or_else(|| "session authority missing".to_owned())
                            .and_then(|lease| {
                                lease.with_current(|| {
                                    crate::session_persistence::save_account_metadata_at_root(
                                        &self.persistence_root,
                                        &metadata,
                                    )
                                })
                            })
                            .is_err()
                    {
                        self.credential_storage_warning =
                            Some("THUdo 私有凭证库已清理，但账号恢复状态更新失败".to_owned());
                        let _ = crate::session_persistence::revoke_authority(
                            &self.persistence_root,
                            self.recovery_lease.as_ref(),
                            None,
                        );
                    }
                    self.resume_account_metadata = Some(metadata);
                }
            }
        }
        if credentials_are_explicitly_rejected {
            self.require_identity_login("统一认证凭证已失效，请重新登录");
        }
        self.record_primary_auth_error(error)
    }

    fn load_private_credential_for_boundary(&mut self, username: &str) -> Option<String> {
        if self.private_credential_attempted
            || !self.remember_credentials
            || self.credential_username.as_deref() != Some(username)
        {
            return None;
        }
        self.private_credential_attempted = true;
        match self.load_credential_for_current_authority(username) {
            Ok(Some(stored)) => {
                if stored.stage.is_some_and(|stage| {
                    self.stage_context_available_for_cache() && stage != self.stage
                }) {
                    self.credential_storage_warning =
                        Some("本地凭证与学段恢复信息不一致，请重新登录确认学段".to_owned());
                    return None;
                }
                Some(stored.password)
            }
            Ok(None) => None,
            Err(crate::credential_store::CredentialStoreError::Backend) => {
                // This boundary has not submitted a password yet.  A
                // temporary vault lock/I/O failure may be retried after the
                // storage becomes available; it is not evidence that the
                // account credential is invalid.
                self.private_credential_attempted = false;
                self.credential_storage_warning =
                    Some("THUdo 私有凭证库暂时不可用，自动续接需要重新登录".to_owned());
                None
            }
            Err(_) => None,
        }
    }

    fn persist_opt_in_credential(&mut self, user: &UserIdentity) {
        self.credentials_persisted = false;
        self.private_credential_attempted = false;
        if !self.remember_credentials {
            return;
        }
        let Some(password) = self.primary_password.as_deref() else {
            self.credential_storage_warning = Some("自动续接凭证未保留，请重新登录".to_owned());
            return;
        };
        let stage = self
            .stage_context_available_for_cache()
            .then_some(self.stage);
        match self.save_credential_for_current_authority(&user.username, password, stage) {
            Ok(()) => {
                self.credential_storage_warning = None;
                self.credentials_persisted = true;
                self.credential_username = Some(user.username.clone());
            }
            Err(_) => {
                self.credential_storage_warning =
                    Some("自动续接凭证无法保存到 THUdo 私有凭证库，退出后需要重新登录".to_owned());
            }
        }
    }

    fn persist_resume_state(&mut self, user: &UserIdentity) -> Result<(), String> {
        if !self.persist_sessions {
            return Ok(());
        }
        let identity = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        if !self.service_session_is_proven(ServiceId::Identity)
            || identity.user.as_ref() != Some(user)
        {
            return Err(self.record_error("统一认证会话尚未通过当前证明，不能保存恢复状态"));
        }
        if self.recovery_lease.is_none() {
            self.recovery_lease =
                crate::session_persistence::SessionLease::current(&self.persistence_root)?;
        }
        self.check_recovery_authority()?;
        let lease = self
            .recovery_lease
            .clone()
            .ok_or_else(|| "请先完成统一认证".to_owned())?;
        if self.sdk_identity_snapshot_once && self.identity_snapshot_written {
            self.identity
                .transport()
                .disable_cookie_snapshot_persistence();
            return Ok(());
        }
        if self.sdk_identity_snapshot_once {
            // SDK snapshots represent only the Identity checkpoint. The
            // shared Runtime Cookie jar is intentionally not observed after
            // this commit because later service and SelfService handoffs can
            // add cookies from separate account domains.
            self.identity
                .transport()
                .disable_cookie_snapshot_persistence();
        } else {
            // The legacy App runtime retains its existing response-level
            // refresh semantics until that client is migrated to the SDK.
            self.identity
                .transport()
                .enable_cookie_snapshot_persistence_with_lease(
                    &self.persistence_root,
                    &user.username,
                    &self.fingerprint,
                    self.portal_bootstrapped,
                    lease.clone(),
                )
                .map_err(|_| self.record_error("登录状态 Cookie 保存边界无效"))?;
        }
        let cookies = self
            .identity
            .transport()
            .cookie_jar()
            .snapshot_bytes()
            .map_err(|error| self.record_error(error))?;
        let mut snapshot =
            crate::session_persistence::ResumeSnapshot::new(&user.username, &cookies)
                .map_err(|error| self.record_error(error))?;
        snapshot = snapshot
            .with_device_fingerprint(&self.fingerprint)
            .map_err(|_| String::from("设备恢复元数据无效"))?;
        snapshot.portal_bootstrap_completed = self.portal_bootstrapped;
        let mut metadata =
            crate::session_persistence::ResumeAccountMetadata::new_with_stage_selection(
                &user.username,
                self.stage_context_available_for_cache()
                    .then_some(self.stage),
                Some(&self.fingerprint),
                self.credentials_persisted,
                self.stage_selection_explicit,
            )
            .map_err(|_| String::from("账号恢复元数据无效"))?;
        if !self.sdk_identity_snapshot_once
            && self.self_service_account_owner.as_deref() == Some(user.username.as_str())
        {
            metadata.self_service_username = self.self_service_account_username.clone();
            metadata.self_service_resume_allowed = self.usereg_resume_allowed;
        }
        let persistence_result = lease.with_current(|| {
            crate::session_persistence::save_resume_state_at_root(
                &self.persistence_root,
                &snapshot,
                &metadata,
            )
        });
        if persistence_result.is_err() {
            // Do not let a failed paired commit leave the response-level
            // Cookie writer active. It would otherwise recreate a session
            // snapshot without the matching recovery metadata.
            self.identity
                .transport()
                .disable_cookie_snapshot_persistence();
            return Err(self.record_error("登录状态无法完整保存到本地，请检查应用数据目录权限"));
        }
        if self.sdk_identity_snapshot_once {
            self.identity_snapshot_written = true;
        }
        self.resume_account_metadata = Some(metadata);
        crate::session_persistence::record_resume_diagnostic_at(
            &self.persistence_root,
            "persisted",
        );
        Ok(())
    }

    /// Persists resume state after a successful live business read without
    /// changing that read's result or runtime error state. Legacy runtimes
    /// refresh their Cookie snapshot here; the SDK runtime has a one-shot
    /// Identity checkpoint and leaves the durable snapshot unchanged after
    /// its first successful commit.
    ///
    /// Login and recovery boundaries still use the strict persistence method,
    /// where a local storage failure must be reported. A normal business read
    /// has already been verified by its adapter/parser, so a snapshot write
    /// failure is best effort and only emits a fixed, non-sensitive warning.
    fn persist_resume_state_after_live_read(&mut self, user: &UserIdentity, service: &'static str) {
        self.finish_business_recovery(service);
        if !self.persist_sessions {
            return;
        }
        let previous_error = self.last_error.clone();
        if self.persist_resume_state(user).is_err() {
            tracing::warn!(
                target: "thukit::storage",
                event = "resume_state_refresh_failed",
                service,
                reason = "storage_io"
            );
        }
        self.last_error = previous_error;
    }

    /// Persists resume state when an independent service completes a live
    /// read in the same runtime. TUNet and USEREG can exist without an
    /// Identity user, so this is deliberately a safe no-op unless the current
    /// Identity proof is already live. Legacy runtimes may refresh the shared
    /// Cookie snapshot; the SDK's one-shot checkpoint is not refreshed by
    /// later business or SelfService responses. An independent read must never
    /// fail merely because resume state cannot be persisted.
    fn persist_identity_resume_state_after_live_read(&mut self, service: &'static str) {
        if !self.persist_sessions || !self.service_session_is_proven(ServiceId::Identity) {
            return;
        }
        let Some(user) = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .clone()
        else {
            return;
        };
        self.persist_resume_state_after_live_read(&user, service);
    }

    fn record_card_session_error(&mut self, error: impl std::fmt::Display) -> String {
        self.invalidate_service_session(ServiceId::CampusCard);
        self.record_error(error)
    }

    fn reset_for_login(&mut self, recovery_only: bool) {
        // A recovery-only login still crosses the normal primary-login reset
        // boundary, but it must not forget the one-shot recovery guards
        // belonging to the service read that caused it. Capture only safe
        // in-memory state here; the password remains owned by the login call
        // and is dropped at the identity boundary below.
        let recovery_refresh_attempted = recovery_only
            .then(|| self.automatic_refresh_attempted.clone())
            .unwrap_or_default();
        let recovery_refresh_results = recovery_only
            .then(|| self.automatic_refresh_results.clone())
            .unwrap_or_default();
        let recovery_resume_metadata = recovery_only
            .then(|| self.resume_account_metadata.clone())
            .flatten();
        let recovery_credentials_persisted = recovery_only && self.credentials_persisted;
        let recovery_lifecycle = recovery_only.then(|| self.recovery.clone());

        if self.persist_sessions {
            // A login attempt is not yet a successful account boundary. Drop
            // only the old Cookie snapshot so it cannot be mistaken for a
            // current live session, but keep the separately validated account
            // metadata and private-vault opt-in until the new login proves an
            // account. A transient network, portal, or captcha failure must
            // not make the next process lose its only automatic-recovery
            // locator.
            if recovery_only {
                if let Some(lease) = &self.recovery_lease {
                    let _ = lease.with_current(|| {
                        crate::session_persistence::clear_session_at_root(&self.persistence_root)
                    });
                }
            }
        }
        let self_service_username = self.self_service_account_username.clone();
        let self_service_owner = self.self_service_account_owner.clone();
        let preserve_cookies = recovery_only && !self.sdk_identity_snapshot_once;
        let usereg_resume_allowed = preserve_cookies
            && (self.usereg_resume_allowed || self.service_session_is_proven(ServiceId::Usereg));
        self.reset_sessions_with_cookie_policy(preserve_cookies);
        self.self_service_account_username = self_service_username;
        self.self_service_account_owner = self_service_owner;
        self.usereg_resume_allowed = usereg_resume_allowed;
        if recovery_only {
            self.automatic_refresh_attempted = recovery_refresh_attempted;
            self.automatic_refresh_results = recovery_refresh_results;
            self.recovery = recovery_lifecycle.unwrap_or_default();
            self.resume_account_metadata = recovery_resume_metadata;
            // The password came from an already explicit private-vault opt-in.
            // Keeping this boolean does not retain the password and lets a
            // recovery that pauses for 2FA preserve the existing safe
            // recovery metadata.
            self.credentials_persisted = recovery_credentials_persisted;
        } else {
            // A fresh explicit login starts a new account/credential boundary.
            // Do not let the previous account's opt-in state influence the
            // login page or a later status snapshot before this login proves
            // and persists its own choice.
            self.credentials_persisted = false;
            self.credential_username = None;
        }
    }

    fn reset_sessions(&mut self) {
        self.reset_sessions_with_cookie_policy(false);
    }

    fn reset_sessions_with_cookie_policy(&mut self, preserve_cookies: bool) {
        self.recovery = RecoveryLifecycle::default();
        self.automatic_refresh_attempted.clear();
        self.automatic_refresh_results.clear();
        for service in [
            ServiceId::Registrar,
            ServiceId::Learn,
            ServiceId::Identity,
            ServiceId::Info,
            ServiceId::Usereg,
            ServiceId::Library,
            ServiceId::CampusCard,
        ] {
            let state = self.coordinator.registry().snapshot_for(service).state;
            if state != ServiceSessionState::Anonymous {
                let _ = self.coordinator.logout(service);
            }
        }
        self.identity
            .transport()
            .disable_cookie_snapshot_persistence();
        self.identity_snapshot_written = false;
        if preserve_cookies {
            self.identity.reset_pending_authentication();
        } else {
            let _ = self.identity.reset_transport(DEFAULT_USER_AGENT);
        }
        self.restored_session = false;
        self.resolver = None;
        self.learn_source = None;
        self.grades_source = None;
        self.semester = self.semester_config.clone();
        self.semester_first_day = None;
        self.semester_last_day = None;
        self.semester_schedule_snapshot = None;
        self.learn_course_ids.clear();
        self.learn_course_records = None;
        self.learn_homework = learn_homework_runtime::HomeworkRuntimeState::default();
        self.stage = self.stage_preference;
        self.stage_detected = !self.stage_auto_detection;
        self.info_adapter = None;
        self.info_roaming_url = None;
        self.thos = thos_runtime::ThosRuntimeState::default();
        self.invalidate_info_news_links();
        self.info_subscription_selectors.clear();
        self.info_subscription_owner = None;
        self.info_subscription_at = None;
        self.info_news_dispatched_subscriptions.clear();
        self.info_news_favorite_write_epoch = None;
        self.library_adapter = None;
        self.library_area_tree_prefetch = None;
        self.library_root_ids.clear();
        self.library_floor_ids.clear();
        self.library_seat_section_ids.clear();
        self.library_confirmed_seat_windows.clear();
        self.library_confirmed_seats.clear();
        self.library_seat_hierarchy_active = false;
        self.library_section_ids.clear();
        self.classroom_adapter = None;
        self.classroom_buildings = None;
        self.classroom_cached_directory = None;
        self.electricity_adapter = None;
        self.electricity_proof = None;
        self.electricity_remainder_prefetch = None;
        self.physical_exam_adapter = None;
        self.physical_exam_proof = None;
        self.program_adapter = None;
        self.program_proof = None;
        self.assessment_adapter = None;
        self.assessment_proof = None;
        self.pending_assessment_form = None;
        self.invoice_adapter = None;
        self.invoice_proof = None;
        self.card_client = None;
        self.card_session = None;
        self.card_auth_attempted = false;
        self.pending_card_password = None;
        self.usereg_adapter = None;
        self.usereg_pending = None;
        self.self_service_account_owner = None;
        self.usereg_resume_allowed = false;
        self.clear_usereg_device_targets();
        self.login_services = login_services::LoginServicesState::default();
        // Account logout discards the in-process disconnect capability but
        // never sends a portal disconnect or treats network state as Auth.
        self.tunet_connection_target = None;
        self.primary_password = None;
        self.trust_device_requested = false;
        self.remember_credentials = false;
        self.credentials_persisted = false;
        self.private_credential_attempted = false;
        self.credential_username = None;
        self.credential_recovery_attempted = false;
        self.recovery_only_pending_second_factor = false;
        self.credential_storage_warning = None;
        self.trusted_device_status = None;
        self.stage_selection_explicit = false;
        self.portal_bootstrapped = false;
        self.current_recovery_portal_proof = CurrentRecoveryPortalProof::None;
        self.service_refresh_depth = 0;
        self.portal_password_required = false;
        self.portal_failure = None;
        self.registrar_handoff_failure = None;
        self.registrar_grade_handoff_failure = None;
        self.service_second_factor = None;
        self.portal_csrf = None;
        self.resume_account_metadata = None;
    }
}

fn valid_library_area_ids(areas: &[crate::library_read::LibraryAreaDto]) -> HashSet<u64> {
    fn visit(areas: &[crate::library_read::LibraryAreaDto], ids: &mut HashSet<u64>) {
        for area in areas {
            if area.id > 0 && area.is_valid != Some(false) {
                ids.insert(area.id);
                visit(&area.child_areas, ids);
            }
        }
    }
    let mut ids = HashSet::new();
    visit(areas, &mut ids);
    ids
}

fn local_ipv4_address() -> Result<String, String> {
    // A UDP connect to auth4 reports the default route's source address.
    // With a full-tunnel VPN this is utun's 198.18/15 proxy address, even
    // though the campus Wi-Fi/Ethernet interface remains online. Enumerate
    // active physical interfaces instead; this is a local OS read only.
    select_physical_ipv4(local_ipv4_interfaces()?).map(|ip| ip.to_string())
}

#[derive(Debug)]
struct LocalIpv4Interface {
    name: String,
    address: Ipv4Addr,
    up: bool,
    running: bool,
}

fn select_physical_ipv4(
    interfaces: impl IntoIterator<Item = LocalIpv4Interface>,
) -> Result<Ipv4Addr, String> {
    let mut addresses = interfaces
        .into_iter()
        .filter(|interface| {
            interface.up
                && interface.running
                && is_physical_interface_name(&interface.name)
                && is_usable_local_ipv4(interface.address)
        })
        .map(|interface| interface.address)
        .collect::<Vec<_>>();
    addresses.sort_unstable();
    addresses.dedup();
    match addresses.as_slice() {
        [address] => Ok(*address),
        [] => Err("tunet physical IPv4 address unavailable".into()),
        _ => Err("tunet physical IPv4 address ambiguous".into()),
    }
}

fn is_physical_interface_name(name: &str) -> bool {
    // macOS uses enN for Wi-Fi and Ethernet. Linux uses en*, eth* or wl*.
    // TUN/utun, bridges, container adapters and loopback are intentionally
    // excluded rather than allowing the default route to determine identity.
    name.strip_prefix("en")
        .is_some_and(|suffix| !suffix.is_empty())
        || name.starts_with("eth")
        || name.starts_with("wl")
}

fn is_usable_local_ipv4(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first != 0
        && first != 127
        && first < 224
        && !(first == 169 && second == 254)
        && !(first == 198 && (18..=19).contains(&second))
}

#[cfg(unix)]
fn local_ipv4_interfaces() -> Result<Vec<LocalIpv4Interface>, String> {
    use std::{ffi::CStr, ptr};

    struct IfaddrsGuard(*mut libc::ifaddrs);
    impl Drop for IfaddrsGuard {
        fn drop(&mut self) {
            // SAFETY: getifaddrs owns the list until this guard is dropped.
            unsafe { libc::freeifaddrs(self.0) };
        }
    }

    let mut head = ptr::null_mut();
    // SAFETY: the out-pointer is valid and the OS initializes it on success.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Err("tunet local interface enumeration failed".into());
    }
    let _guard = IfaddrsGuard(head);
    let mut interfaces = Vec::new();
    let mut current = head;
    while !current.is_null() {
        // SAFETY: current belongs to the live getifaddrs list. IPv4 sockaddr
        // is cast only after checking sa_family; both pointers are checked.
        let item = unsafe { &*current };
        if !item.ifa_name.is_null() && !item.ifa_addr.is_null() {
            let sockaddr = unsafe { &*item.ifa_addr };
            if i32::from(sockaddr.sa_family) == libc::AF_INET {
                let addr = unsafe { &*(item.ifa_addr as *const libc::sockaddr_in) };
                let name = unsafe { CStr::from_ptr(item.ifa_name) };
                if let Ok(name) = name.to_str() {
                    interfaces.push(LocalIpv4Interface {
                        name: name.to_owned(),
                        address: Ipv4Addr::from(addr.sin_addr.s_addr.to_ne_bytes()),
                        up: item.ifa_flags & (libc::IFF_UP as u32) != 0,
                        running: item.ifa_flags & (libc::IFF_RUNNING as u32) != 0,
                    });
                }
            }
        }
        current = item.ifa_next;
    }
    Ok(interfaces)
}

#[cfg(not(unix))]
fn local_ipv4_interfaces() -> Result<Vec<LocalIpv4Interface>, String> {
    Err("tunet physical IPv4 enumeration unavailable on this platform".into())
}

fn same_origin(left: &Url, right: &Url) -> bool {
    left.scheme() == right.scheme()
        && left.host_str() == right.host_str()
        && left.port_or_known_default() == right.port_or_known_default()
        && left.username().is_empty()
        && left.password().is_none()
        && right.username().is_empty()
        && right.password().is_none()
}

fn map_usereg_captcha(image: UseregCaptchaImage) -> UseregCaptchaDto {
    UseregCaptchaDto {
        content_type: image.content_type,
        bytes: image.bytes,
    }
}

fn resolve_cache_path(value: &str, persistence_root: &Path) -> PathBuf {
    if value.trim().is_empty() {
        // The application-owned default must survive normal process restarts
        // and live in the same private data root as the resumable session.
        // Falling back to the OS temp directory made a successful
        // course/calendar cache disappear during cleanup and placed its
        // parent outside the app's private storage boundary.
        return persistence_root.join("cache").join(DEFAULT_CACHE_FILE);
    }
    PathBuf::from(value)
}

/// Resolve a cache path for a Runtime with persistent session state.
///
/// `create_runtime` is a public bridge entry point, so a non-empty path is
/// untrusted input even though the production Flutter caller currently passes
/// an empty string. Persistent cache files are confined to their explicitly
/// selected private root, which may differ from the account/session root.
/// Accepting an arbitrary path would allow a caller to redirect account-bound
/// data and the adjacent device marker outside the host boundary. Keep
/// fixture-only, non-persistent runtimes free to use their isolated paths, but
/// fail closed for the production boundary.
fn resolve_persistent_cache_path(value: &str, cache_root: &Path) -> Result<PathBuf, String> {
    let path = resolve_cache_path(value, cache_root);
    if !path.is_absolute() {
        return Err(String::from("缓存路径必须是绝对路径"));
    }

    // Do not accept lexical escapes even when they happen to resolve back
    // under the root today.  This keeps the allowlist stable if a parent is
    // later replaced or reconfigured.
    if path
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(String::from("缓存路径必须位于应用私有数据目录"));
    }

    let root = fs::canonicalize(cache_root).map_err(|_| String::from("应用私有数据目录不可用"))?;
    let existing =
        nearest_existing_path(&path).ok_or_else(|| String::from("缓存路径的父目录不可用"))?;
    let existing =
        fs::canonicalize(existing).map_err(|_| String::from("缓存路径的父目录不可用"))?;
    if !existing.starts_with(&root) {
        return Err(String::from("缓存路径必须位于应用私有数据目录"));
    }

    // If the final target already exists, canonicalize it as well.  This
    // rejects a symlinked cache file whose parent itself is inside the private
    // root but whose target is elsewhere.
    if path.exists() {
        let target = fs::canonicalize(&path).map_err(|_| String::from("缓存路径不可用"))?;
        if !target.starts_with(&root) {
            return Err(String::from("缓存路径必须位于应用私有数据目录"));
        }
    }

    Ok(path)
}

fn nearest_existing_path(path: &Path) -> Option<PathBuf> {
    let mut current = path.to_path_buf();
    loop {
        if current.exists() {
            return Some(current);
        }
        if !current.pop() {
            return None;
        }
    }
}

fn validation_campus_date_range(date: NaiveDate) -> Result<DateRange, String> {
    let timezone = FixedOffset::east_opt(8 * 60 * 60)
        .ok_or_else(|| String::from("campus validation timezone is invalid"))?;
    let next = date
        .succ_opt()
        .ok_or_else(|| String::from("campus validation date is invalid"))?;
    let midnight = NaiveTime::from_hms_opt(0, 0, 0)
        .ok_or_else(|| String::from("campus validation time is invalid"))?;
    let start = timezone
        .from_local_datetime(&date.and_time(midnight))
        .single()
        .ok_or_else(|| String::from("campus validation start is invalid"))?
        .with_timezone(&Utc);
    let end = timezone
        .from_local_datetime(&next.and_time(midnight))
        .single()
        .ok_or_else(|| String::from("campus validation end is invalid"))?
        .with_timezone(&Utc);
    DateRange::new(start, end).map_err(|error| error.to_string())
}

/// Clamp today's seat query to the current campus minute, matching the
/// reference client. The exact upstream window is validated separately
/// before this helper is called; expired or stale selections cannot dispatch
/// an unbounded date/time request after a dialog remains open overnight.
fn library_seat_request_start_at(
    day: &str,
    start_time: &str,
    end_time: &str,
    now: DateTime<Utc>,
) -> Result<String, &'static str> {
    let selected_day =
        NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| "图书馆查询日期无效，请重新选择")?;
    let today = campus_date_at(now);
    let tomorrow = today.succ_opt().ok_or("图书馆查询日期无效，请重新选择")?;
    if selected_day != today && selected_day != tomorrow {
        return Err("图书馆查询日期已过期，请重新选择");
    }
    let start =
        NaiveTime::parse_from_str(start_time, "%H:%M").map_err(|_| "图书馆时段无效，请重新选择")?;
    let end =
        NaiveTime::parse_from_str(end_time, "%H:%M").map_err(|_| "图书馆时段无效，请重新选择")?;
    if start >= end {
        return Err("图书馆时段无效，请重新选择");
    }
    if selected_day == tomorrow {
        return Ok(start.format("%H:%M").to_string());
    }
    let campus_time = now.with_timezone(
        &FixedOffset::east_opt(8 * 60 * 60).expect("campus timezone offset is valid"),
    );
    let current = NaiveTime::from_hms_opt(campus_time.hour(), campus_time.minute(), 0)
        .expect("campus time is valid");
    if current >= end {
        return Err("图书馆该时段已结束，请选择其他时段");
    }
    Ok(std::cmp::max(start, current).format("%H:%M").to_string())
}

fn parse_semester_boundary_date(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    if let Ok(datetime) = DateTime::parse_from_rfc3339(value) {
        return Some(datetime.date_naive());
    }
    for format in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y/%m/%d %H:%M:%S%.f",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
    ] {
        if let Ok(datetime) = NaiveDateTime::parse_from_str(value, format) {
            return Some(datetime.date());
        }
    }
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(value, "%Y/%m/%d"))
        .ok()
}

/// Learn exposes the registration boundary, which may be a weekend. Match
/// thu-info-lib's teaching calendar: Monday stays put, Tuesday–Friday align
/// to the preceding Monday, and Saturday/Sunday align to the next Monday.
fn semester_teaching_first_day(registration_day: NaiveDate) -> Option<NaiveDate> {
    let weekday = registration_day.weekday().num_days_from_monday();
    let offset = match weekday {
        5 => 2,
        6 => 1,
        other => -i64::from(other),
    };
    registration_day.checked_add_signed(chrono::Duration::days(offset))
}

/// A legacy weekend cache covers the entire adjusted term and can be reused.
/// A Tuesday–Friday cache omits the preceding Monday; reject that candidate
/// so a live read fetches the expanded range instead of inventing empty days.
fn schedule_cache_teaching_range(
    payload: &SemesterScheduleCachePayload,
) -> Option<(NaiveDate, DateRange)> {
    let first_day = semester_teaching_first_day(payload.first_day)?;
    if first_day < payload.first_day {
        return None;
    }
    campus_date_range_between(first_day, payload.last_day)
        .ok()
        .map(|range| (first_day, range))
}

fn campus_date_range_between(start: NaiveDate, end: NaiveDate) -> Result<DateRange, String> {
    if start > end {
        return Err(String::from("当前学期日期范围无效"));
    }
    let timezone = FixedOffset::east_opt(8 * 60 * 60)
        .ok_or_else(|| String::from("campus semester timezone is invalid"))?;
    let next = end
        .succ_opt()
        .ok_or_else(|| String::from("当前学期结束日期超出支持范围"))?;
    let midnight = NaiveTime::from_hms_opt(0, 0, 0)
        .ok_or_else(|| String::from("campus semester midnight is invalid"))?;
    let start = timezone
        .from_local_datetime(&start.and_time(midnight))
        .single()
        .ok_or_else(|| String::from("campus semester start is invalid"))?
        .with_timezone(&Utc);
    let end = timezone
        .from_local_datetime(&next.and_time(midnight))
        .single()
        .ok_or_else(|| String::from("campus semester end is invalid"))?
        .with_timezone(&Utc);
    DateRange::new(start, end).map_err(|error| error.to_string())
}

fn semester_week_count(first_day: NaiveDate, last_day: NaiveDate) -> u32 {
    let days = (last_day - first_day).num_days().saturating_add(1);
    days.max(1)
        .saturating_add(6)
        .checked_div(7)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(u32::MAX)
        .max(1)
}

fn current_semester_week(first_day: NaiveDate, week_count: u32) -> u32 {
    current_semester_week_on(first_day, week_count, campus_date_at(Utc::now()))
}

fn current_semester_week_on(first_day: NaiveDate, week_count: u32, today: NaiveDate) -> u32 {
    let week = if today <= first_day {
        1
    } else {
        u32::try_from((today - first_day).num_days().div_euclid(7) + 1).unwrap_or(u32::MAX)
    };
    week.clamp(1, week_count.max(1))
}

fn schedule_cache_matches(
    payload: &SemesterScheduleCachePayload,
    username: &str,
    semester: &str,
    stage: AcademicStage,
    first_day: NaiveDate,
    last_day: NaiveDate,
) -> bool {
    if !schedule_cache_matches_context(payload, username, semester, stage)
        || payload.semester != semester
        || payload.stage != stage
        || payload.first_day != first_day
        || payload.last_day != last_day
    {
        return false;
    }

    true
}

fn schedule_cache_matches_context(
    payload: &SemesterScheduleCachePayload,
    username: &str,
    configured_semester: &str,
    stage: AcademicStage,
) -> bool {
    if !schedule_cache_payload_is_valid(payload, username)
        || payload.stage != stage
        || (configured_semester != AUTO_SEMESTER && payload.semester != configured_semester)
    {
        return false;
    }
    true
}

fn schedule_cache_payload_is_valid(payload: &SemesterScheduleCachePayload, username: &str) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.semester.trim().is_empty()
        || payload.semester == AUTO_SEMESTER
        || payload.semester.len() > 64
        || payload
            .semester
            .chars()
            .any(|value| value.is_control() || matches!(value, '/' | '?' | '#'))
        || payload.first_day > payload.last_day
        || schedule_cache_teaching_range(payload).is_none()
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
    {
        return false;
    }

    let timezone = FixedOffset::east_opt(8 * 60 * 60).expect("campus timezone is valid");
    let mut ids = HashSet::new();
    payload.events.iter().all(|event| {
        let Some(end) = event.ends_at else {
            return false;
        };
        let local_date = event.starts_at.with_timezone(&timezone).date_naive();
        !event.title.trim().is_empty()
            && end > event.starts_at
            && local_date >= payload.first_day
            && local_date <= payload.last_day
            && ids.insert(event.id)
    })
}

fn schedule_cache_index_payload_is_valid(
    payload: &SemesterScheduleCacheIndexPayload,
    username: &str,
    stage: AcademicStage,
) -> bool {
    payload.account_scope == cache_account_scope(username)
        && payload.stage == stage
        && cache_semester_is_safe(&payload.semester)
        && payload.first_day <= payload.last_day
        && payload.generated_at <= Utc::now() + chrono::Duration::minutes(5)
}

fn schedule_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= SEMESTER_SCHEDULE_CACHE_MAX_AGE.as_secs() as i64
}

fn academic_stage_name(stage: AcademicStage) -> &'static str {
    match stage {
        AcademicStage::Undergraduate => "undergraduate",
        AcademicStage::Graduate => "graduate",
    }
}

fn resolve_fingerprint(cache_path: &Path) -> String {
    let fingerprint_path = cache_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(DEVICE_FINGERPRINT_FILE);

    if let Ok(value) = fs::read_to_string(&fingerprint_path) {
        let value = value.trim();
        if is_device_fingerprint(value) {
            return value.to_owned();
        }
    }

    let fingerprint = Uuid::new_v4().simple().to_string();
    // A read-only or otherwise unavailable cache directory should not prevent
    // a first login.  The next successful construction can try persistence
    // again, while the current runtime still uses the correct wire shape.
    let _ = fs::write(&fingerprint_path, &fingerprint);
    fingerprint
}

fn is_device_fingerprint(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn academic_cache_path(
    base: &Path,
    username: &str,
    semester: &str,
    stage: AcademicStage,
) -> PathBuf {
    // Domain-separate the exact academic context, rather than reusing an
    // account-only snapshot for another semester or degree stage. Legacy
    // account-only cache files are intentionally not read or migrated.
    let stage = match stage {
        AcademicStage::Undergraduate => "undergraduate",
        AcademicStage::Graduate => "graduate",
    };
    let context = serde_json::to_string(&("academic-v2", username.trim(), semester, stage))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

/// Stable cache location for the latest validated day-scoped overview of one
/// account and academic stage.  Unlike the legacy semester-specific path,
/// this can be resolved immediately after restart while the live Learn
/// semester is still `auto`.  The path remains account-hashed and stage
/// separated; the payload's date and schema envelope provide the remaining
/// validation boundary.
fn overview_cache_path_for_account_stage(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "academic-overview-v2",
        username.trim(),
        academic_stage_name(stage),
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn academic_schedule_cache_path(
    base: &Path,
    username: &str,
    semester: &str,
    stage: AcademicStage,
) -> PathBuf {
    let overview_path = academic_cache_path(base, username, semester, stage);
    let parent = overview_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = overview_path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("thyou-overview");
    let extension = overview_path.extension().and_then(|value| value.to_str());
    let file_name = match extension {
        Some(extension) if !extension.is_empty() => {
            format!("{stem}-semester-schedule.{extension}")
        }
        _ => format!("{stem}-semester-schedule"),
    };
    parent.join(file_name)
}

/// Legacy location used by the pre-semester-scoped schedule cache. It remains
/// recognizable only for a strict, one-way migration of a validated payload;
/// new writes never use this path, so changing semesters cannot overwrite one
/// another anymore.
fn academic_schedule_cache_path_for_account_stage(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> PathBuf {
    let stage = match stage {
        AcademicStage::Undergraduate => "undergraduate",
        AcademicStage::Graduate => "graduate",
    };
    let context = serde_json::to_string(&("academic-schedule-v2", username.trim(), stage))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

/// Stable account/stage pointer for the most recently verified schedule. The
/// pointer contains no events and cannot itself be returned as a schedule.
fn academic_schedule_cache_index_path_for_account_stage(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "academic-schedule-index-v1",
        username.trim(),
        academic_stage_name(stage),
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn registrar_grades_cache_path(
    base: &Path,
    username: &str,
    semester: &str,
    stage: AcademicStage,
    report_kind: Option<&str>,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "registrar-grades-v1",
        username.trim(),
        semester.trim(),
        academic_stage_name(stage),
        report_kind.unwrap_or("all"),
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn registrar_exams_cache_path(
    base: &Path,
    username: &str,
    semester: &str,
    stage: AcademicStage,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "registrar-undergraduate-exams-v1",
        username.trim(),
        semester.trim(),
        academic_stage_name(stage),
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn registrar_current_semester_cache_path(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "registrar-current-semester-v1",
        username.trim(),
        academic_stage_name(stage),
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn info_news_cache_path(
    base: &Path,
    username: &str,
    feed: &str,
    page: u32,
    page_size: u32,
    source_id: Option<&str>,
    channel_id: Option<&str>,
    keyword: &str,
    channel_filter_label: Option<&str>,
    exact_match: bool,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "info-news-page-v1",
        username.trim(),
        feed,
        page,
        page_size,
        source_id.unwrap_or(""),
        channel_id.unwrap_or(""),
        keyword,
        channel_filter_label.unwrap_or(""),
        exact_match,
    ))
    .expect("cache scope contains only strings and booleans");
    account_cache_path(base, &context)
}

fn info_news_detail_cache_path(
    base: &Path,
    username: &str,
    article_id: &str,
    bound_link: &str,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "info-news-detail-v1",
        username.trim(),
        article_id.trim(),
        bound_link,
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn cache_account_scope(username: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(b"thyou-cache-owner-v1\0");
    hasher.update(username.trim().as_bytes());
    hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(40), |mut output, byte| {
            use std::fmt::Write;

            let _ = write!(output, "{byte:02x}");
            output
        })
}

fn campus_overview_cache_payload_is_valid(
    payload: &CampusOverviewCachePayload,
    username: &str,
    stage: AcademicStage,
    requested_date: NaiveDate,
    configured_semester: &str,
) -> bool {
    payload.account_scope == cache_account_scope(username)
        && payload.stage == stage
        && payload.date == requested_date
        && payload.overview.date == requested_date
        && payload.overview.semester.as_deref().is_none_or(|semester| {
            cache_semester_is_safe(semester)
                && (configured_semester == AUTO_SEMESTER || semester == configured_semester)
        })
        && payload.generated_at == payload.overview.generated_at
        && payload.generated_at <= Utc::now() + chrono::Duration::minutes(5)
}

fn read_account_bound_overview_cache(
    cache: &JsonFileCache<CampusOverviewCachePayload>,
    username: &str,
    stage: AcademicStage,
    requested_date: NaiveDate,
    configured_semester: &str,
    now: SystemTime,
) -> CampusOverviewFacadeDto {
    let cached = match cache.read() {
        Ok(Some(envelope))
            if campus_overview_cache_payload_is_valid(
                &envelope.payload,
                username,
                stage,
                requested_date,
                configured_semester,
            ) && campus_overview_cache_saved_at_is_usable(&envelope.saved_at, now) =>
        {
            Ok(Some(JsonCacheEnvelope {
                schema_version: CAMPUS_OVERVIEW_CACHE_SCHEMA_VERSION,
                service: CAMPUS_OVERVIEW_CACHE_SERVICE.to_owned(),
                saved_at: envelope.saved_at,
                payload: envelope.payload.overview,
            }))
        }
        Ok(Some(_)) => {
            // A valid envelope with a different owner, stage, or requested
            // day is a cache miss for this read.  It must never be exposed as
            // a stale overview or used to authorize a live request.
            return CampusOverviewFacade::from_cache(
                requested_date,
                Ok(None),
                now,
                CAMPUS_OVERVIEW_CACHE_MAX_AGE,
            );
        }
        Ok(None) => Ok(None),
        Err(error) => Err(error),
    };
    CampusOverviewFacade::from_cache(requested_date, cached, now, CAMPUS_OVERVIEW_CACHE_MAX_AGE)
}

fn campus_overview_cache_saved_at_is_usable(saved_at: &str, now: SystemTime) -> bool {
    let Ok(saved_at_millis) = saved_at.parse::<u128>() else {
        return false;
    };
    let Ok(now_millis) = now.duration_since(std::time::UNIX_EPOCH) else {
        return false;
    };
    let now_millis = now_millis.as_millis();
    if saved_at_millis > now_millis {
        return false;
    }
    let age_millis = now_millis.saturating_sub(saved_at_millis);
    let max_stale_millis = CAMPUS_OVERVIEW_CACHE_MAX_STALE_AGE.as_millis();
    age_millis <= max_stale_millis
}

fn cache_context_text_is_safe(value: &str, allow_empty: bool) -> bool {
    let value = value.trim();
    (allow_empty || !value.is_empty())
        && value.len() <= 256
        && !value.chars().any(|character| character.is_control())
}

fn cache_semester_is_safe(value: &str) -> bool {
    cache_context_text_is_safe(value, false)
        && value != AUTO_SEMESTER
        && !value.contains(['/', '?', '#'])
}

fn registrar_grades_cache_payload_is_valid(
    payload: &RegistrarGradesCachePayload,
    username: &str,
    configured_semester: &str,
    stage: AcademicStage,
    report_kind: Option<&str>,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.stage != stage
        || !cache_semester_is_safe(&payload.semester)
        || (configured_semester != AUTO_SEMESTER && payload.semester != configured_semester)
        || payload.report_kind.as_deref() != report_kind
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
    {
        return false;
    }

    let mut seen = HashSet::new();
    payload.courses.iter().all(|course| {
        cache_context_text_is_safe(&course.course_name, false)
            && course.credit.is_finite()
            && course.credit >= 0.0
            && cache_context_text_is_safe(&course.grade, false)
            && course
                .grade_point
                .is_none_or(|point| point.is_finite() && point >= 0.0)
            && course.semester == payload.semester
            && cache_context_text_is_safe(&course.semester, false)
            && seen.insert((&course.course_name, &course.semester))
    })
}

fn registrar_exams_cache_payload_is_valid(
    payload: &RegistrarExamsCachePayload,
    username: &str,
    configured_semester: &str,
    stage: AcademicStage,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.stage != stage
        || !cache_semester_is_safe(&payload.semester)
        || (configured_semester != AUTO_SEMESTER && payload.semester != configured_semester)
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
    {
        return false;
    }

    if stage == AcademicStage::Graduate {
        return graduate_exams::cache_rows_are_valid(payload);
    }
    if payload.calendar_window.is_some() {
        return false;
    }

    let mut seen = HashSet::new();
    payload.exams.iter().all(|exam| {
        cache_context_text_is_safe(&exam.course_code, false)
            && cache_context_text_is_safe(&exam.course_sequence, false)
            && cache_context_text_is_safe(&exam.course_name, false)
            && (1..=12).contains(&exam.exam_month)
            && (1..=days_in_month(exam.exam_month)).contains(&exam.exam_day)
            && cache_context_text_is_safe(&exam.exam_weekday, false)
            && cache_context_text_is_safe(&exam.exam_session, false)
            && cache_context_text_is_safe(&exam.schedule_raw, false)
            && cache_context_text_is_safe(&exam.location, false)
            && exam
                .department
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && exam
                .category
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && exam
                .instructor
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && exam.headcount.is_none_or(|value| value <= 1_000_000)
            && seen.insert((&exam.course_code, &exam.course_sequence, &exam.schedule_raw))
    })
}

fn registrar_current_semester_cache_payload_is_valid(
    payload: &RegistrarCurrentSemesterCachePayload,
    username: &str,
    stage: AcademicStage,
) -> bool {
    payload.account_scope == cache_account_scope(username)
        && payload.stage == stage
        && cache_semester_is_safe(&payload.semester)
        && crate::learn::validate_semester_id(&payload.semester).is_ok()
        && payload.generated_at <= Utc::now() + chrono::Duration::minutes(5)
}

fn registrar_current_semester_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    cache_is_usable(generated_at, REGISTRAR_CURRENT_SEMESTER_CACHE_MAX_STALE_AGE)
}

fn read_registrar_current_semester_cache(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> Option<String> {
    let path = registrar_current_semester_cache_path(base, username, stage);
    let cache = JsonFileCache::<RegistrarCurrentSemesterCachePayload>::new(
        &path,
        REGISTRAR_CURRENT_SEMESTER_CACHE_SCHEMA_VERSION,
        REGISTRAR_CURRENT_SEMESTER_CACHE_SERVICE,
    );
    match cache.read() {
        Ok(Some(envelope))
            if registrar_current_semester_cache_payload_is_valid(
                &envelope.payload,
                username,
                stage,
            ) && registrar_current_semester_cache_is_usable(&envelope.payload.generated_at) =>
        {
            Some(envelope.payload.semester)
        }
        Ok(Some(_)) | Ok(None) => None,
        Err(error) => {
            tracing::warn!(
                target: "thukit::storage",
                event = "registrar_current_semester_cache_read_failed",
                reason = "cache_unavailable",
                error = %error
            );
            None
        }
    }
}

fn persist_registrar_current_semester_cache(
    base: &Path,
    username: &str,
    stage: AcademicStage,
    semester: &str,
    generated_at: DateTime<Utc>,
) {
    let payload = RegistrarCurrentSemesterCachePayload {
        account_scope: cache_account_scope(username),
        semester: semester.to_owned(),
        stage,
        generated_at,
    };
    if !registrar_current_semester_cache_payload_is_valid(&payload, username, stage) {
        return;
    }
    let cache = JsonFileCache::<RegistrarCurrentSemesterCachePayload>::new(
        registrar_current_semester_cache_path(base, username, stage),
        REGISTRAR_CURRENT_SEMESTER_CACHE_SCHEMA_VERSION,
        REGISTRAR_CURRENT_SEMESTER_CACHE_SERVICE,
    );
    if let Err(error) = cache.write(&payload) {
        tracing::warn!(
            target: "thukit::storage",
            event = "registrar_current_semester_cache_write_failed",
            reason = "storage_io",
            error = %error
        );
    }
}

fn info_news_cache_option_is_valid(value: &Option<String>) -> bool {
    value
        .as_deref()
        .is_none_or(|value| cache_context_text_is_safe(value, false))
}

fn info_news_cache_option_matches(value: &Option<String>, expected: Option<&str>) -> bool {
    value.as_deref() == expected
}

fn info_news_cache_payload_is_valid(
    payload: &InfoNewsPageCachePayload,
    username: &str,
    feed: &str,
    page: u32,
    page_size: u32,
    source_id: Option<&str>,
    channel_id: Option<&str>,
    keyword: &str,
    channel_filter_label: Option<&str>,
    exact_match: bool,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.feed != feed
        || payload.page != page
        || payload.page_size != page_size
        || !info_news_cache_option_matches(&payload.source_id, source_id)
        || !info_news_cache_option_matches(&payload.channel_id, channel_id)
        || payload.keyword != keyword
        || !info_news_cache_option_matches(&payload.channel_filter_label, channel_filter_label)
        || payload.exact_match != exact_match
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        || !matches!(feed, "list" | "search")
        || page == 0
        || (feed == "list" && !(1..=INFO_NEWS_MAX_PAGE_SIZE).contains(&page_size))
        || (feed == "search" && page_size != 0)
        || !cache_context_text_is_safe(&payload.keyword, true)
        || !info_news_cache_option_is_valid(&payload.source_id)
        || !info_news_cache_option_is_valid(&payload.channel_id)
        || !info_news_cache_option_is_valid(&payload.channel_filter_label)
        || payload.items.len() > INFO_NEWS_MAX_PAGE_SIZE as usize
    {
        return false;
    }

    let mut ids = HashSet::new();
    payload.items.iter().all(|item| {
        cache_context_text_is_safe(&item.id, false)
            && cache_context_text_is_safe(&item.title, false)
            && cache_context_text_is_safe(&item.link, false)
            && cache_context_text_is_safe(&item.published_at, false)
            && cache_context_text_is_safe(&item.source, false)
            && cache_context_text_is_safe(&item.channel, false)
            && ids.insert(item.id.as_str())
    })
}

fn info_news_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, INFO_NEWS_CACHE_MAX_AGE)
}

/// True when a cached list/search page is not known to be older than the last
/// favorite write this account confirmed.
///
/// A favorite write changes the `favorited` flag every list and search page
/// carries, and the cache is keyed by account and query rather than by that
/// flag, so a page generated before the write would otherwise be served as if
/// it still described the account.  Favorites and subscription reads are never
/// served from this cache, so only these two feeds consult the record.
fn info_news_page_cache_is_still_current(
    runtime: &CampusRuntime,
    username: &str,
    generated_at: &DateTime<Utc>,
) -> bool {
    runtime
        .info_news_favorite_write_epoch
        .as_ref()
        .is_none_or(|(owner, written_at)| owner != username || *generated_at >= *written_at)
}

fn info_news_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= INFO_NEWS_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn info_news_detail_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, INFO_NEWS_DETAIL_CACHE_MAX_AGE)
}

fn info_news_detail_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= INFO_NEWS_DETAIL_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn cache_markup_is_safe(value: &str, allow_empty: bool) -> bool {
    (allow_empty || !value.is_empty())
        && value.len() <= 1_000_000
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn info_news_detail_cache_payload_is_valid(
    payload: &InfoNewsDetailCachePayload,
    username: &str,
    article_id: &str,
    bound_link: &str,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.article_id != article_id
        || payload.bound_link != bound_link
        || !cache_context_text_is_safe(&payload.article_id, false)
        || !cache_context_text_is_safe(&payload.bound_link, false)
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        // Some pinned legacy policies intentionally have no title. A real
        // body and strict account/article/link binding remain mandatory.
        || !cache_context_text_is_safe(&payload.title, true)
        || !cache_markup_is_safe(&payload.content_html, true)
        || !cache_markup_is_safe(&payload.summary, true)
        || (payload.content_html.is_empty() && payload.summary.is_empty())
        || payload.attachments.len() > 128
    {
        return false;
    }

    let mut ids = HashSet::new();
    payload.attachments.iter().all(|attachment| {
        cache_context_text_is_safe(&attachment.id, false)
            && cache_context_text_is_safe(&attachment.name, false)
            && ids.insert(attachment.id.as_str())
    })
}

fn map_info_news_cache_payload(
    payload: &InfoNewsPageCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> InfoNewsPageDto {
    InfoNewsPageDto {
        feed: payload.feed.clone(),
        items: payload.items.clone(),
        empty: payload.items.is_empty(),
        generated_at: Some(payload.generated_at.to_rfc3339()),
        source: Some(source.to_owned()),
        status: Some(status.to_owned()),
        error,
    }
}

fn map_info_news_detail_cache_payload(
    payload: &InfoNewsDetailCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> InfoNewsDetailResultDto {
    InfoNewsDetailResultDto {
        id: payload.article_id.clone(),
        title: payload.title.clone(),
        content_html: payload.content_html.clone(),
        summary: payload.summary.clone(),
        attachments: payload.attachments.clone(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

fn library_area_cache_path(base: &Path, username: &str) -> PathBuf {
    let context = serde_json::to_string(&("library-area-tree-v1", username.trim()))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn library_segment_cache_path(base: &Path, username: &str, section_id: u64) -> PathBuf {
    let context = serde_json::to_string(&("library-day-segments-v1", username.trim(), section_id))
        .expect("cache scope contains strings and an integer");
    account_cache_path(base, &context)
}

fn classroom_building_cache_path(base: &Path, username: &str) -> PathBuf {
    let context = serde_json::to_string(&("classroom-building-directory-v1", username.trim()))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn electricity_history_cache_path(base: &Path, username: &str) -> PathBuf {
    let context = serde_json::to_string(&("electricity-payment-history-v1", username.trim()))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn electricity_remainder_cache_path(base: &Path, username: &str) -> PathBuf {
    let context = serde_json::to_string(&("electricity-remainder-v1", username.trim()))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn campus_card_account_cache_path(base: &Path, username: &str) -> PathBuf {
    let context = serde_json::to_string(&("campus-card-account-v1", username.trim()))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn campus_card_transaction_cache_path(
    base: &Path,
    username: &str,
    start_date: &str,
    end_date: &str,
    transaction_type: &str,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "campus-card-transactions-v1",
        username.trim(),
        start_date,
        end_date,
        transaction_type,
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn campus_card_transaction_type_name(value: CampusCardTransactionType) -> &'static str {
    match value {
        CampusCardTransactionType::Any => "any",
        CampusCardTransactionType::Consumption => "consumption",
        CampusCardTransactionType::Recharge => "recharge",
        CampusCardTransactionType::Subsidy => "subsidy",
    }
}

fn parse_campus_card_transaction_type(value: &str) -> Result<CampusCardTransactionType, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "any" => Ok(CampusCardTransactionType::Any),
        "consumption" => Ok(CampusCardTransactionType::Consumption),
        "recharge" => Ok(CampusCardTransactionType::Recharge),
        "subsidy" => Ok(CampusCardTransactionType::Subsidy),
        _ => Err(String::from("校园卡交易类型无效")),
    }
}

fn library_campus_date_is_current_or_tomorrow(day: NaiveDate, now: DateTime<Utc>) -> bool {
    let today = campus_date_at(now);
    day == today || Some(day) == today.succ_opt()
}

fn library_area_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, LIBRARY_AREA_CACHE_MAX_AGE)
}

fn library_area_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= LIBRARY_AREA_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn library_segment_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, LIBRARY_SEGMENT_CACHE_MAX_AGE)
}

fn library_segment_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= LIBRARY_SEGMENT_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn library_area_tree_cache_payload_is_valid(
    payload: &LibraryAreaTreeCachePayload,
    username: &str,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        || payload.areas.len() > 4096
    {
        return false;
    }

    fn visit(
        area: &crate::library_read::LibraryAreaDto,
        depth: usize,
        seen: &mut HashSet<u64>,
    ) -> bool {
        depth <= 16
            && area.id > 0
            && cache_context_text_is_safe(&area.name, false)
            && area
                .name_merge
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && area
                .english_name
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && area
                .english_name_merge
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && area.total_count.is_none_or(|value| value <= 10_000_000)
            && area
                .unavailable_space
                .is_none_or(|value| value <= 10_000_000)
            && area.available_count.is_none_or(|value| value <= 10_000_000)
            && area.point_x.is_none_or(f64::is_finite)
            && area.point_y.is_none_or(f64::is_finite)
            && seen.insert(area.id)
            && area
                .child_areas
                .iter()
                .all(|child| visit(child, depth + 1, seen))
    }

    let mut seen = HashSet::new();
    payload.areas.iter().all(|area| visit(area, 0, &mut seen))
}

fn library_day_segments_cache_payload_is_valid(
    payload: &LibraryDaySegmentsCachePayload,
    username: &str,
    section_id: u64,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.section_id != section_id
        || section_id == 0
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        || payload.segments.len() > 512
    {
        return false;
    }

    let mut seen = HashSet::new();
    payload.segments.iter().all(|segment| {
        let day = NaiveDate::parse_from_str(&segment.day, "%Y-%m-%d");
        let start = NaiveTime::parse_from_str(&segment.start_time, "%H:%M")
            .or_else(|_| NaiveTime::parse_from_str(&segment.start_time, "%H:%M:%S"));
        let end = NaiveTime::parse_from_str(&segment.end_time, "%H:%M")
            .or_else(|_| NaiveTime::parse_from_str(&segment.end_time, "%H:%M:%S"));
        segment.id > 0
            && day.is_ok()
            && start.is_ok()
            && end.is_ok()
            && start.unwrap() < end.unwrap()
            && cache_context_text_is_safe(&segment.day, false)
            && cache_context_text_is_safe(&segment.start_time, false)
            && cache_context_text_is_safe(&segment.end_time, false)
            && seen.insert(segment.id)
    })
}

fn map_library_area_cache_payload(
    payload: &LibraryAreaTreeCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> LibraryAreaTreeResultDto {
    LibraryAreaTreeResultDto {
        areas: payload.areas.clone(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

fn map_library_segment_cache_payload(
    payload: &LibraryDaySegmentsCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> LibraryDaySegmentsResultDto {
    LibraryDaySegmentsResultDto {
        section_id: payload.section_id,
        segments: payload.segments.clone(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
    }
}

fn classroom_building_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, CLASSROOM_BUILDING_CACHE_MAX_AGE)
}

fn classroom_building_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= CLASSROOM_BUILDING_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn electricity_history_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, ELECTRICITY_HISTORY_CACHE_MAX_AGE)
}

fn electricity_history_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= ELECTRICITY_HISTORY_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn electricity_remainder_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, ELECTRICITY_REMAINDER_CACHE_MAX_AGE)
}

fn electricity_remainder_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    cache_is_usable(generated_at, ELECTRICITY_REMAINDER_CACHE_MAX_STALE_AGE)
}

fn campus_card_account_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, CAMPUS_CARD_ACCOUNT_CACHE_MAX_AGE)
}

fn campus_card_account_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    cache_is_usable(generated_at, CAMPUS_CARD_ACCOUNT_CACHE_MAX_STALE_AGE)
}

fn campus_card_transaction_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, CAMPUS_CARD_TRANSACTION_CACHE_MAX_AGE)
}

fn campus_card_transaction_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= CAMPUS_CARD_TRANSACTION_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn classroom_building_cache_payload_is_valid(
    payload: &ClassroomBuildingCachePayload,
    username: &str,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        || payload.buildings.len() > 4096
    {
        return false;
    }
    payload.buildings.iter().all(|building| {
        cache_context_text_is_safe(&building.name, false) && building.week_number <= 256
    })
}

fn electricity_history_cache_payload_is_valid(
    payload: &ElectricityPaymentHistoryCachePayload,
    username: &str,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        || payload.records.len() > 100_000
    {
        return false;
    }
    payload.records.iter().all(|record| {
        record.source_columns.len() == 6
            && record
                .source_columns
                .iter()
                .all(|value| cache_context_text_is_safe(value, true))
            && cache_context_text_is_safe(&record.occurred_at, false)
            && record.amount.is_finite()
            && !record.status.trim().is_empty()
            && cache_context_text_is_safe(&record.status, false)
    })
}

fn electricity_remainder_cache_payload_is_valid(
    payload: &ElectricityRemainderCachePayload,
    username: &str,
) -> bool {
    payload.account_scope == cache_account_scope(username)
        && payload.generated_at <= Utc::now() + chrono::Duration::minutes(5)
        && payload.remainder.is_finite()
        && !payload.update_time.trim().is_empty()
        && cache_context_text_is_safe(&payload.update_time, false)
}

fn campus_card_account_cache_payload_is_valid(
    payload: &CampusCardAccountCachePayload,
    username: &str,
) -> bool {
    const MAX_CARD_CENTS: i64 = 100_000_000_000;

    if payload.account_scope != cache_account_scope(username)
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
    {
        return false;
    }

    let account = &payload.account;
    let optional_text_is_safe = |value: &Option<String>| {
        value
            .as_deref()
            .is_none_or(|value| cache_context_text_is_safe(value, false))
    };
    cache_context_text_is_safe(&account.display_name, false)
        && optional_text_is_safe(&account.display_name_latin)
        && cache_context_text_is_safe(&account.department_name, false)
        && optional_text_is_safe(&account.department_name_latin)
        && (0..=1_000_000_000).contains(&account.department_id)
        && optional_text_is_safe(&account.gender)
        && cache_context_text_is_safe(&account.effective_at, false)
        && cache_context_text_is_safe(&account.valid_until, false)
        && (0..=MAX_CARD_CENTS).contains(&account.balance_cents)
        && cache_context_text_is_safe(&account.card_status, false)
        && cache_context_text_is_safe(&account.last_transaction_at, true)
        && (0..=MAX_CARD_CENTS).contains(&account.daily_limit_cents)
        && (0..=MAX_CARD_CENTS).contains(&account.one_time_limit_cents)
}

fn campus_card_transaction_cache_payload_is_valid(
    payload: &CampusCardTransactionCachePayload,
    username: &str,
    start_date: &str,
    end_date: &str,
    transaction_type: CampusCardTransactionType,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.start_date != start_date
        || payload.end_date != end_date
        || payload.transaction_type != campus_card_transaction_type_name(transaction_type)
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        || payload.transactions.len() > 1_000
    {
        return false;
    }
    let mut seen = HashSet::new();
    payload.transactions.iter().all(|transaction| {
        cache_context_text_is_safe(&transaction.transaction_id, false)
            && cache_context_text_is_safe(&transaction.summary, false)
            && cache_context_text_is_safe(&transaction.occurred_at, false)
            && transaction.post_balance_cents >= 0
            && transaction.amount_cents.unsigned_abs() <= 100_000_000_000
            && cache_context_text_is_safe(&transaction.merchant_address, true)
            && transaction
                .merchant_name
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && cache_context_text_is_safe(&transaction.transaction_name, false)
            && seen.insert(transaction.transaction_id.as_str())
    })
}

fn days_in_month(month: u8) -> u8 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    }
}

fn cache_is_fresh(generated_at: &DateTime<Utc>, max_age: Duration) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= max_age.as_secs() as i64
}

fn cache_is_usable(generated_at: &DateTime<Utc>, max_stale_age: Duration) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= max_stale_age.as_secs() as i64
}

fn schedule_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    cache_is_usable(generated_at, SEMESTER_SCHEDULE_CACHE_MAX_STALE_AGE)
}

fn registrar_grades_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    cache_is_usable(generated_at, REGISTRAR_GRADES_CACHE_MAX_STALE_AGE)
}

fn registrar_exams_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    cache_is_usable(generated_at, REGISTRAR_EXAMS_CACHE_MAX_STALE_AGE)
}

fn map_grade_cache_payload(
    payload: &RegistrarGradesCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> CampusGradeReportDto {
    CampusGradeReportDto {
        stage: academic_stage_name(payload.stage).to_owned(),
        report_kind: payload.report_kind.clone(),
        courses: payload.courses.clone(),
        generated_at: Some(payload.generated_at.to_rfc3339()),
        source: Some(source.to_owned()),
        status: Some(status.to_owned()),
        error,
    }
}

fn map_exam_cache_payload(
    payload: &RegistrarExamsCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> CampusExamReportDto {
    CampusExamReportDto {
        stage: academic_stage_name(payload.stage).to_owned(),
        exam_count: payload.exams.len().try_into().unwrap_or(u32::MAX),
        exams: payload.exams.clone(),
        generated_at: Some(payload.generated_at.to_rfc3339()),
        source: Some(source.to_owned()),
        status: Some(status.to_owned()),
        error,
    }
}

fn learn_semester_cache_path_for_account_stage(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> PathBuf {
    let stage = academic_stage_name(stage);
    let context = serde_json::to_string(&("learn-semester-v1", username.trim(), stage))
        .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn learn_course_list_cache_path(
    base: &Path,
    username: &str,
    semester: &str,
    stage: AcademicStage,
) -> PathBuf {
    let stage = academic_stage_name(stage);
    let context = serde_json::to_string(&(
        "learn-course-list-v1",
        username.trim(),
        semester.trim(),
        stage,
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn learn_announcement_cache_path(
    base: &Path,
    username: &str,
    semester: &str,
    stage: AcademicStage,
    course_id: &str,
) -> PathBuf {
    let context = serde_json::to_string(&(
        "learn-announcement-list-v1",
        username.trim(),
        semester.trim(),
        academic_stage_name(stage),
        course_id.trim(),
    ))
    .expect("cache scope contains only strings");
    account_cache_path(base, &context)
}

fn learn_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= LEARN_CACHE_MAX_AGE.as_secs() as i64
}

fn learn_course_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    cache_is_usable(generated_at, LEARN_COURSE_LIST_CACHE_MAX_STALE_AGE)
}

fn learn_announcement_cache_is_fresh(generated_at: &DateTime<Utc>) -> bool {
    cache_is_fresh(generated_at, LEARN_ANNOUNCEMENT_CACHE_MAX_AGE)
}

fn learn_announcement_cache_is_usable(generated_at: &DateTime<Utc>) -> bool {
    let age = Utc::now()
        .signed_duration_since(*generated_at)
        .num_seconds();
    age >= 0 && age <= LEARN_ANNOUNCEMENT_CACHE_MAX_STALE_AGE.as_secs() as i64
}

fn learn_semester_cache_payload_is_valid(
    payload: &LearnSemesterCachePayload,
    username: &str,
    stage: AcademicStage,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.stage != stage
        || crate::learn::validate_semester_id(&payload.semester).is_err()
        || payload.first_day > payload.last_day
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
        || payload.available_semesters.is_empty()
    {
        return false;
    }

    let mut seen = HashSet::new();
    payload.available_semesters.iter().all(|semester| {
        crate::learn::validate_semester_id(semester).is_ok() && seen.insert(semester)
    }) && payload
        .available_semesters
        .iter()
        .any(|semester| semester == &payload.semester)
}

fn learn_course_list_cache_payload_is_valid(
    payload: &LearnCourseListCachePayload,
    username: &str,
    semester: &str,
    stage: AcademicStage,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.stage != stage
        || payload.semester != semester
        || crate::learn::validate_semester_id(&payload.semester).is_err()
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
    {
        return false;
    }

    let mut ids = HashSet::new();
    payload.courses.iter().all(|course| {
        !course.course_id.trim().is_empty()
            && !course.course_id.chars().any(char::is_control)
            && !course.title.trim().is_empty()
            && !course.title.chars().any(char::is_control)
            && course.course_code.as_ref().is_none_or(|value| {
                !value.trim().is_empty() && !value.chars().any(char::is_control)
            })
            && course.instructor.as_ref().is_none_or(|value| {
                !value.trim().is_empty() && !value.chars().any(char::is_control)
            })
            && course
                .semester
                .as_ref()
                .is_none_or(|value| value == &payload.semester)
            && ids.insert(course.course_id.as_str())
    })
}

fn learn_announcement_cache_payload_is_valid(
    payload: &LearnAnnouncementCachePayload,
    username: &str,
    semester: &str,
    stage: AcademicStage,
    course_id: &str,
) -> bool {
    if payload.account_scope != cache_account_scope(username)
        || payload.semester != semester
        || payload.stage != stage
        || payload.course_id != course_id
        || !cache_semester_is_safe(&payload.semester)
        || crate::learn::validate_semester_id(&payload.semester).is_err()
        || !cache_context_text_is_safe(&payload.course_id, false)
        || payload.course_id.contains(['/', '?', '#'])
        || payload.generated_at > Utc::now() + chrono::Duration::minutes(5)
    {
        return false;
    }

    let mut seen = HashSet::new();
    payload.announcements.iter().all(|announcement| {
        announcement.course_id == payload.course_id
            && cache_context_text_is_safe(&announcement.course_id, false)
            && cache_context_text_is_safe(&announcement.announcement_id, false)
            && cache_context_text_is_safe(&announcement.title, false)
            && cache_context_text_is_safe(&announcement.published_at, false)
            && DateTime::parse_from_rfc3339(&announcement.published_at).is_ok()
            && announcement.expires_at.as_deref().is_none_or(|value| {
                cache_context_text_is_safe(value, false)
                    && DateTime::parse_from_rfc3339(value).is_ok()
            })
            && announcement
                .publisher
                .as_deref()
                .is_none_or(|value| cache_context_text_is_safe(value, false))
            && seen.insert(announcement.announcement_id.as_str())
    })
}

/// The account cache path is one-way hashed, so the catalog's auto-semester
/// probe cannot derive one announcement filename when its semester/course
/// context is not known yet. Restrict the scan to the exact filename family
/// generated from this cache base instead of accepting every JSON file in the
/// parent directory as a candidate.
fn account_cache_candidate_matches_base(base: &Path, candidate: &Path) -> bool {
    if candidate.parent() != base.parent() {
        return false;
    }

    let Some(base_stem) = base.file_stem().and_then(|value| value.to_str()) else {
        return false;
    };
    let Some(candidate_name) = candidate.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    let prefix = format!("{base_stem}-");
    let Some(hash_and_extension) = candidate_name.strip_prefix(&prefix) else {
        return false;
    };

    let hash = match base.extension().and_then(|value| value.to_str()) {
        Some(extension) if !extension.is_empty() => {
            let suffix = format!(".{extension}");
            let Some(hash) = hash_and_extension.strip_suffix(&suffix) else {
                return false;
            };
            hash
        }
        _ => hash_and_extension,
    };

    // Most account-scoped caches use the exact `base-<sha1>` name.  The
    // semester schedule is deliberately derived from that same path and
    // appends `-semester-schedule`, so keep the filename-family probe broad
    // enough to inspect it; each caller still compares the candidate with its
    // exact Rust-generated path after decoding and validating the envelope.
    let (account_hash, suffix) = if hash.len() >= 40 {
        hash.split_at(40)
    } else {
        return false;
    };
    account_hash
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        && (suffix.is_empty()
            || (suffix.starts_with('-')
                && suffix[1..]
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')))
}

// A cache directory is application-owned, but it can still contain stale or
// unrelated files after upgrades. Directory probes must remain bounded so a
// cache miss cannot become an unbounded startup/read operation.
const MAX_ACCOUNT_CACHE_SCAN_CANDIDATES: usize = 4096;

/// Finds a semester from an already persisted Registrar report when the
/// account/stage pointer is missing (for example after an older installation
/// or a partial cache migration). The scan is intentionally bounded and only
/// accepts the exact Rust-generated grade/exam path after decoding a typed,
/// account-bound envelope. It never treats the result as a live proof.
fn find_registrar_cache_semester(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> Option<String> {
    let parent = base.parent()?;
    let report_kind = match stage {
        AcademicStage::Undergraduate => Some("first_degree"),
        AcademicStage::Graduate => None,
    };
    let entries = fs::read_dir(parent).ok()?;
    let mut newest: Option<(DateTime<Utc>, String)> = None;

    for entry in entries.take(MAX_ACCOUNT_CACHE_SCAN_CANDIDATES).flatten() {
        let path = entry.path();
        if !account_cache_candidate_matches_base(base, &path) {
            continue;
        }
        let Ok(Some(envelope)) = read_untyped_json_envelope(&path) else {
            continue;
        };
        if envelope.saved_at.parse::<u128>().is_err() {
            continue;
        }

        if envelope.schema_version == REGISTRAR_GRADES_CACHE_SCHEMA_VERSION
            && envelope.service == REGISTRAR_GRADES_CACHE_SERVICE
        {
            let Ok(payload) =
                serde_json::from_value::<RegistrarGradesCachePayload>(envelope.payload.clone())
            else {
                continue;
            };
            if !registrar_grades_cache_payload_is_valid(
                &payload,
                username,
                AUTO_SEMESTER,
                stage,
                report_kind,
            ) || !registrar_grades_cache_is_usable(&payload.generated_at)
            {
                continue;
            }
            let expected_path =
                registrar_grades_cache_path(base, username, &payload.semester, stage, report_kind);
            if path != expected_path {
                continue;
            }
            if newest
                .as_ref()
                .is_none_or(|(generated_at, _)| payload.generated_at > *generated_at)
            {
                newest = Some((payload.generated_at, payload.semester));
            }
            continue;
        }

        if envelope.schema_version == REGISTRAR_EXAMS_CACHE_SCHEMA_VERSION
            && envelope.service == graduate_exams::cache_service(stage)
        {
            let Ok(payload) =
                serde_json::from_value::<RegistrarExamsCachePayload>(envelope.payload)
            else {
                continue;
            };
            if !registrar_exams_cache_payload_is_valid(&payload, username, AUTO_SEMESTER, stage)
                || !registrar_exams_cache_is_usable(&payload.generated_at)
            {
                continue;
            }
            let expected_path =
                registrar_exams_cache_path(base, username, &payload.semester, stage);
            if path != expected_path {
                continue;
            }
            if newest
                .as_ref()
                .is_none_or(|(generated_at, _)| payload.generated_at > *generated_at)
            {
                newest = Some((payload.generated_at, payload.semester));
            }
        }
    }

    newest.map(|(_, semester)| semester)
}

/// Finds a validated Learn course-list cache after a process restart when the
/// separate current-semester envelope is absent. The filename is accepted
/// only after the payload's account/stage/semester binding and the exact
/// Rust-generated path agree.
fn find_learn_course_cache_semester(
    base: &Path,
    username: &str,
    stage: AcademicStage,
) -> Option<String> {
    let parent = base.parent()?;
    let entries = fs::read_dir(parent).ok()?;
    let mut newest: Option<(DateTime<Utc>, String)> = None;

    for entry in entries.take(MAX_ACCOUNT_CACHE_SCAN_CANDIDATES).flatten() {
        let path = entry.path();
        if !account_cache_candidate_matches_base(base, &path) {
            continue;
        }
        let Ok(Some(envelope)) = read_untyped_json_envelope(&path) else {
            continue;
        };
        if envelope.schema_version != LEARN_CACHE_SCHEMA_VERSION
            || envelope.service != LEARN_COURSE_LIST_CACHE_SERVICE
            || envelope.saved_at.parse::<u128>().is_err()
        {
            continue;
        }
        let Ok(payload) = serde_json::from_value::<LearnCourseListCachePayload>(envelope.payload)
        else {
            continue;
        };
        if !learn_course_list_cache_payload_is_valid(&payload, username, &payload.semester, stage)
            || !learn_course_cache_is_usable(&payload.generated_at)
        {
            continue;
        }
        let expected_path = learn_course_list_cache_path(base, username, &payload.semester, stage);
        if path != expected_path {
            continue;
        }
        if newest
            .as_ref()
            .is_none_or(|(generated_at, _)| payload.generated_at > *generated_at)
        {
            newest = Some((payload.generated_at, payload.semester));
        }
    }

    newest.map(|(_, semester)| semester)
}

/// Finds a validated semester schedule when the exact semester is not yet in
/// memory (normally after an app restart). The candidate filename must belong
/// to this cache base, and the payload must prove both the account/stage and
/// the exact generated semester path. The old account+stage file is accepted
/// only as a narrowly identified migration source; unrelated cache files are
/// never deserialized through the typed cache or removed by this probe.
fn find_semester_schedule_cache(
    base: &Path,
    username: &str,
    stage: AcademicStage,
    expected_semester: Option<&str>,
) -> Option<SemesterScheduleCacheCandidate> {
    let parent = base.parent()?;
    let entries = fs::read_dir(parent).ok()?;
    let legacy_path = academic_schedule_cache_path_for_account_stage(base, username, stage);
    let mut newest = None;

    for entry in entries.take(MAX_ACCOUNT_CACHE_SCAN_CANDIDATES).flatten() {
        let path = entry.path();
        if !account_cache_candidate_matches_base(base, &path) {
            continue;
        }
        let Ok(Some(envelope)) = read_untyped_json_envelope(&path) else {
            continue;
        };
        if envelope.schema_version != SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION
            || envelope.service != SEMESTER_SCHEDULE_CACHE_SERVICE
            || envelope.saved_at.parse::<u128>().is_err()
        {
            continue;
        }
        let Ok(payload) = serde_json::from_value::<SemesterScheduleCachePayload>(envelope.payload)
        else {
            continue;
        };
        if !schedule_cache_payload_is_valid(&payload, username)
            || payload.stage != stage
            || expected_semester.is_some_and(|expected| payload.semester != expected)
        {
            continue;
        }

        let semester_path = academic_schedule_cache_path(base, username, &payload.semester, stage);
        if path != semester_path && path != legacy_path {
            continue;
        }
        if !schedule_cache_is_usable(&payload.generated_at) {
            continue;
        }

        if newest
            .as_ref()
            .is_none_or(|current: &SemesterScheduleCacheCandidate| {
                payload.generated_at > current.payload.generated_at
            })
        {
            newest = Some(SemesterScheduleCacheCandidate {
                payload,
                path: Some(path),
            });
        }
    }

    newest
}

/// Finds an INFO detail cache after a process restart. The in-memory list
/// mapping is intentionally not persisted, so the probe derives no server
/// route from the caller's article id: it accepts only a typed detail envelope
/// whose account/article/link binding is valid and whose path is exactly the
/// Rust-generated path for that same tuple.
fn find_info_news_detail_cache(
    base: &Path,
    username: &str,
    article_id: &str,
) -> Option<(InfoNewsDetailCachePayload, PathBuf)> {
    if !cache_context_text_is_safe(article_id, false) {
        return None;
    }
    let parent = base.parent()?;
    let entries = fs::read_dir(parent).ok()?;
    let mut newest = None;

    for entry in entries.take(MAX_ACCOUNT_CACHE_SCAN_CANDIDATES).flatten() {
        let path = entry.path();
        if !account_cache_candidate_matches_base(base, &path) {
            continue;
        }
        let Ok(Some(envelope)) = read_untyped_json_envelope(&path) else {
            continue;
        };
        if envelope.schema_version != INFO_NEWS_DETAIL_CACHE_SCHEMA_VERSION
            || envelope.service != INFO_NEWS_DETAIL_CACHE_SERVICE
            || envelope.saved_at.parse::<u128>().is_err()
        {
            continue;
        }
        let Ok(payload) = serde_json::from_value::<InfoNewsDetailCachePayload>(envelope.payload)
        else {
            continue;
        };
        if !info_news_detail_cache_payload_is_valid(
            &payload,
            username,
            article_id,
            &payload.bound_link,
        ) || !info_news_detail_cache_is_usable(&payload.generated_at)
        {
            continue;
        }
        let expected_path =
            info_news_detail_cache_path(base, username, article_id, &payload.bound_link);
        if path != expected_path {
            continue;
        }
        if newest
            .as_ref()
            .is_none_or(|current: &(InfoNewsDetailCachePayload, PathBuf)| {
                payload.generated_at > current.0.generated_at
            })
        {
            newest = Some((payload, path));
        }
    }

    newest
}

/// Finds the newest bounded Learn announcement cache for one account and
/// academic stage. This uses a generic-envelope probe instead of opening
/// every file through `JsonFileCache<T>`: a cache directory contains several
/// payload types, and a probe for one type must never delete a valid cache
/// belonging to another service.
///
/// `semester` and `course_id` are optional only for the `auto` recovery and
/// catalog paths. Every returned payload is still checked against its own
/// account scope, stage, validated semester, and normalized course id before
/// it can supply context.
fn find_learn_announcement_cache(
    base: &Path,
    username: &str,
    stage: AcademicStage,
    semester: Option<&str>,
    course_id: Option<&str>,
) -> Option<LearnAnnouncementCachePayload> {
    let parent = base.parent()?;
    let entries = fs::read_dir(parent).ok()?;
    let mut newest = None;

    for entry in entries.take(MAX_ACCOUNT_CACHE_SCAN_CANDIDATES).flatten() {
        let path = entry.path();
        if !account_cache_candidate_matches_base(base, &path) {
            continue;
        }
        let Ok(Some(envelope)) = read_untyped_json_envelope(&path) else {
            continue;
        };
        if envelope.schema_version != LEARN_ANNOUNCEMENT_CACHE_SCHEMA_VERSION
            || envelope.service != LEARN_ANNOUNCEMENT_CACHE_SERVICE
            || envelope.saved_at.parse::<u128>().is_err()
        {
            continue;
        }
        let Ok(payload) = serde_json::from_value::<LearnAnnouncementCachePayload>(envelope.payload)
        else {
            continue;
        };
        if !learn_announcement_cache_payload_is_valid(
            &payload,
            username,
            &payload.semester,
            stage,
            &payload.course_id,
        ) || !learn_announcement_cache_is_usable(&payload.generated_at)
            || semester.is_some_and(|expected| payload.semester != expected)
            || course_id.is_some_and(|expected| payload.course_id != expected)
        {
            continue;
        }
        // The shared filename-family probe also admits the schedule suffix;
        // bind this payload to the exact Rust-generated announcement path
        // before allowing a directory scan to supply account context.
        let expected_path = learn_announcement_cache_path(
            base,
            username,
            &payload.semester,
            stage,
            &payload.course_id,
        );
        if path != expected_path {
            continue;
        }
        if newest
            .as_ref()
            .is_none_or(|current: &LearnAnnouncementCachePayload| {
                payload.generated_at > current.generated_at
            })
        {
            newest = Some(payload);
        }
    }

    newest
}

fn map_learn_announcement_cache_record(
    record: &LearnAnnouncementCacheRecord,
) -> LearnAnnouncementDto {
    LearnAnnouncementDto {
        course_id: record.course_id.clone(),
        announcement_id: record.announcement_id.clone(),
        title: record.title.clone(),
        publisher: record.publisher.clone(),
        // Durable announcement caches intentionally retain list metadata only.
        content: None,
        published_at: record.published_at.clone(),
        expires_at: record.expires_at.clone(),
        read: record.read,
        important: record.important,
        favorited: record.favorited,
        expired: record.expired,
    }
}

fn map_learn_announcement_cache(
    payload: &LearnAnnouncementCachePayload,
    source: &'static str,
    status: &'static str,
    error: Option<String>,
) -> LearnAnnouncementListDto {
    LearnAnnouncementListDto {
        course_id: payload.course_id.clone(),
        generated_at: payload.generated_at.to_rfc3339(),
        source: source.to_owned(),
        status: status.to_owned(),
        error,
        announcements: payload
            .announcements
            .iter()
            .map(map_learn_announcement_cache_record)
            .collect(),
    }
}

fn account_cache_path(base: &Path, username: &str) -> PathBuf {
    let mut hasher = Sha1::new();
    hasher.update(b"thyou-overview-cache-v1\0");
    hasher.update(username.trim().as_bytes());
    let account_key =
        hasher
            .finalize()
            .iter()
            .fold(String::with_capacity(40), |mut output, byte| {
                use std::fmt::Write;

                let _ = write!(output, "{byte:02x}");
                output
            });

    let parent = base.parent().unwrap_or_else(|| std::path::Path::new("."));
    let file_name = base
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_CACHE_FILE);
    let path = std::path::Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("thyou-overview");
    let extension = path.extension().and_then(|value| value.to_str());
    let file_name = match extension {
        Some(extension) if !extension.is_empty() => {
            format!("{stem}-{account_key}.{extension}")
        }
        _ => format!("{stem}-{account_key}"),
    };
    parent.join(file_name)
}

fn public_error(error: String) -> String {
    // Preserve the failed authentication stage at the presentation boundary.
    // Recovery bookkeeping continues to use the original closed reason code.
    let portal_message = match error.as_str() {
        "portal_resource_webvpn_login" => Some("WebVPN 登录状态尚未恢复，请重试"),
        "portal_resource_identity_login" => Some("统一认证登录状态尚未恢复，请重试"),
        "portal_resource_document_login"
        | "portal_resource_login_required"
        | "portal_resume_login_required" => Some("信息门户登录状态尚未恢复，请重试"),
        "portal_resume_csrf_missing"
        | "portal_after_handoff_csrf_missing"
        | "portal_after_handoff_login_required" => Some("信息门户登录状态尚未恢复，请重试"),
        "portal_identity_entry_password_form"
        | "portal_identity_target_password_form"
        | "portal_resume_password_required"
        | "portal_resume_trusted_password_form" => Some("登录恢复需要重新认证"),
        "portal_resume_second_factor_required" => Some("登录恢复需要验证，请完成当前验证"),
        "portal_resume_network" | "portal_resume_sso_network" | "portal_resume_trusted_network" => {
            Some("登录恢复时连接失败，请检查网络后重试")
        }
        "portal_resume_rate_limited" => Some("登录请求过于频繁，请稍后重试"),
        "portal_resume_cookie_http" | "portal_resume_sso_http" => {
            Some("登录恢复请求返回异常，请稍后重试")
        }
        "portal_resume_account_http" => Some("登录状态验证请求返回异常，请稍后重试"),
        "portal_resource_http" => Some("信息门户请求返回异常，请稍后重试"),
        "portal_navigation_target_rejected"
        | "portal_resume_sso_route"
        | "portal_resume_cookie_route"
        | "portal_resume_account_route" => Some("登录跳转未通过验证，请重试"),
        "portal_resume_account_mismatch" => Some("登录账号与当前账号不一致，请重新登录"),
        "portal_resume_account_format" => Some("登录状态响应无法识别，请重试"),
        "portal_resource_unconfirmed" => Some("信息门户响应无法识别，请重试"),
        "portal_resume_unconfirmed" => Some("登录恢复结果尚未确认，请重试"),
        _ => None,
    };
    if let Some(message) = portal_message {
        return message.to_owned();
    }
    let reason = crate::telemetry::diagnostic_reason(&error);
    if reason.starts_with("registrar_grade_") {
        return format!("教务成绩读取未通过验证，请查看诊断（{reason}）");
    }
    if reason.starts_with("identity_bootstrap_") {
        // Every bootstrap failure is decided before a credential exists, so the
        // message must not suggest the account is at fault.  The code stays in
        // parentheses because it is the only thing that separates "the login
        // page changed" from "the network failed" in the acceptance report.
        return format!("统一认证引导未通过，请稍后重试（{reason}）");
    }
    if reason == "library_section_unconfirmed" || reason == "library_sample_budget_exhausted" {
        return format!("图书馆区域目录未确认，请刷新区域（{reason}）");
    }
    if reason.starts_with("campus_card_password_") {
        return format!("校园卡需要当前账号的交互认证（{reason}）");
    }

    for message in [
        "当前会话已退出，但本地凭证清理未完整完成，请检查应用数据目录权限",
        "登录会话已退出或被其他窗口替换，请重新登录",
        "统一认证会话已过期，请重新登录",
        "统一认证凭证已失效，请重新登录",
        "统一认证自动续接需要交互认证，请在登录页完成验证",
        "统一认证自动续接后状态未确认，请重新登录",
        "WebVPN 自动续接后仍要求登录，请重新登录",
        "INFO 登录状态恢复未完成，请重试",
        "图书馆登录状态恢复未完成，请重试",
        "校园卡登录状态恢复未完成，请重试",
        "THUdo 私有凭证库暂时不可用，请稍后重试",
        "网络自助验证码错误，请刷新后重试",
        "网络自助验证码已失效，请手动刷新图片后重试",
        "网络自助登录页面已过期，请重新输入账号密码获取验证码",
        "网络自助用户名或密码错误，请检查后重试",
        "网络自助账号验证未通过，请检查输入后重试",
        "请输入网络自助验证码",
        "请输入网络自助账号",
        "请输入网络自助密码",
        // Fixed INFO news-write refusals.  Every one of these is decided
        // locally, before a request exists, and would otherwise be swallowed
        // by the generic `info` fallback below — telling the caller to retry
        // later when what they must actually do is refresh the list.
        "INFO 服务会话未建立，请先登录后打开信息门户",
        "INFO 服务会话未确认，请先打开信息门户建立会话",
        "校园卡服务会话未建立",
        "INFO 新闻条目引用已失效，请重新打开列表",
        "INFO 新闻编号无效",
        "INFO 新闻写入参数无效，请刷新后重试",
        "INFO 订阅条件必须包含一个关注的来源或栏目",
        "INFO 订阅选择已失效，请刷新订阅规则",
    ] {
        if error == message {
            return message.to_owned();
        }
    }
    // Preserve the owning service when a bounded recovery fails, while keeping
    // the internal handoff details out of the public error. Storage/opt-in
    // warnings are not authentication failures and retain their own category.
    if error.starts_with("INFO ") && error.contains("自动续接") {
        return "INFO 登录状态恢复未完成，请重试".to_owned();
    }
    if error.starts_with("图书馆") && error.contains("自动续接") {
        return "图书馆登录状态恢复未完成，请重试".to_owned();
    }
    if error.starts_with("校园卡") && error.contains("自动续接") {
        return "校园卡登录状态恢复未完成，请重试".to_owned();
    }
    if error.starts_with("服务会话自动续接")
        || error.contains("自动续接失败:")
        || error.contains("自动续接后仍")
        || error.contains("已过期，自动续接未完成")
    {
        return "服务会话自动续接未完成，请重新建立服务会话".to_owned();
    }

    let normalized = error.to_ascii_lowercase();
    for (needle, message) in [
        (
            "webvpn 门户免密码续接网络失败",
            "WebVPN 门户免密码续接网络失败，请稍后重试",
        ),
        (
            "webvpn 门户免密码续接未确认",
            "WebVPN 门户免密码续接未确认，已保留其他会话",
        ),
        (
            "webvpn 门户需要交互认证",
            "WebVPN 门户需要交互认证，已保留其他会话",
        ),
        (
            "校园卡免密码续接网络失败",
            "校园卡免密码续接网络失败，请稍后重试",
        ),
        (
            "校园卡免密码续接未确认",
            "校园卡免密码续接未确认，已保留其他会话",
        ),
        ("校园卡需要交互认证", "校园卡需要交互认证，已保留其他会话"),
        ("校园卡需要二次认证", "校园卡需要二次认证，已保留其他会话"),
    ] {
        if normalized.contains(needle) {
            return message.to_owned();
        }
    }
    if normalized.contains("webvpn 门户需要先完成统一认证")
        || normalized.contains("webvpn 门户需要重新完成统一认证")
    {
        return String::from("WebVPN 门户需要重新完成统一认证");
    }
    if normalized.contains("webvpn 门户网络连接失败") {
        return String::from("WebVPN 门户网络连接失败，请稍后重试");
    }
    if normalized.contains("webvpn 门户登录页响应异常") {
        return String::from("WebVPN 门户登录页响应异常，请稍后重试");
    }
    if normalized.contains("webvpn 门户登录页格式异常") {
        return String::from("WebVPN 门户登录页格式异常，请稍后重试");
    }
    if normalized.contains("webvpn 门户登录加密失败") {
        return String::from("WebVPN 门户登录加密失败，请稍后重试");
    }
    if normalized.contains("webvpn 门户登录响应异常") {
        return String::from("WebVPN 门户登录响应异常，请稍后重试");
    }
    if normalized.contains("webvpn 门户需要二次认证") {
        return String::from("WebVPN 门户需要二次认证，请在登录页完成验证");
    }
    if normalized.contains("webvpn 门户目标页跳转未确认") {
        return String::from("WebVPN 门户目标页跳转未确认，请稍后重试");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:info_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（INFO 路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:webvpn_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（WebVPN 路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:oauth_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（OAuth 路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:foreign_origin") {
        return String::from("WebVPN 门户目标页跳转被拒绝（来源）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:info_origin_variant") {
        return String::from("WebVPN 门户目标页跳转被拒绝（INFO 来源变体）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:webvpn_origin_variant") {
        return String::from("WebVPN 门户目标页跳转被拒绝（WebVPN 来源变体）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:oauth_origin_variant") {
        return String::from("WebVPN 门户目标页跳转被拒绝（OAuth 来源变体）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:identity_origin") {
        return String::from("WebVPN 门户目标页跳转被拒绝（统一认证来源）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:identity_callback_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（统一认证回调路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:identity_submit_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（统一认证提交路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:identity_check_single_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（统一认证 checkSingle 路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:identity_login_form_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（统一认证登录表单路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:identity_other_route") {
        return String::from("WebVPN 门户目标页跳转被拒绝（统一认证其他路径）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:card_origin") {
        return String::from("WebVPN 门户目标页跳转被拒绝（校园卡来源）");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝:other_campus_origin") {
        return String::from("WebVPN 门户目标页跳转被拒绝（其他校园来源）");
    }
    if normalized.contains("webvpn 门户目标页跳转链过长") {
        return String::from("WebVPN 门户目标页跳转链过长，请稍后重试");
    }
    if normalized.contains("webvpn 门户目标页跳转被拒绝") {
        return String::from("WebVPN 门户目标页跳转被拒绝，请稍后重试");
    }
    if normalized.contains("webvpn 门户目标登录页状态未确认")
        || normalized.contains("webvpn 门户凭证提交状态未确认")
        || normalized.contains("webvpn 门户目标页状态未确认")
    {
        return String::from("WebVPN 门户登录状态未确认，请稍后重试");
    }
    if normalized.contains("webvpn 门户登录状态未确认") {
        return String::from("WebVPN 门户登录状态未确认，请稍后重试");
    }
    if normalized.contains("webvpn 门户未返回目标服务跳转") {
        return String::from("WebVPN 门户未返回目标服务跳转");
    }
    if normalized.contains("webvpn 门户目标跳转被拒绝") {
        return String::from("WebVPN 门户目标跳转被拒绝，请稍后重试");
    }
    if normalized.contains("webvpn 门户 oauth 跳转未确认") {
        return String::from("WebVPN 门户 OAuth 跳转未确认，请稍后重试");
    }
    if normalized.contains("webvpn 门户 oauth 跳转被拒绝") {
        return String::from("WebVPN 门户 OAuth 跳转被拒绝，请稍后重试");
    }
    if normalized.contains("webvpn 门户目标配置无效")
        || normalized.contains("webvpn 门户 oauth 配置无效")
        || normalized.contains("webvpn 门户目标端口无效")
    {
        return String::from("WebVPN 门户配置无效");
    }
    if normalized.contains("campus card identity page returned http") {
        return String::from("校园卡登录页响应异常，请稍后重试");
    }
    if normalized.contains("campus card identity page has no public key") {
        return String::from("校园卡登录页格式异常，请稍后重试");
    }
    if normalized.contains("campus card identity page:")
        || normalized.contains("campus card identity login:")
        || normalized.contains("campus card handoff:")
    {
        return String::from("校园卡统一认证网络失败，请稍后重试");
    }
    if normalized.contains("校园卡统一认证未返回服务跳转") {
        return String::from("校园卡统一认证未返回服务跳转");
    }
    if normalized.contains("校园卡服务会话未建立") {
        return String::from("校园卡登录状态未确认，请稍后重试");
    }
    // The identity layer already classified the failure. A generic "login
    // failed" must not turn captcha/session/service errors into a claim that
    // the user entered an incorrect password.
    if normalized.contains("identity login page requires an image captcha") {
        return String::from("统一认证需要图形验证码，App 暂未支持该验证流程，登录未完成");
    }
    if normalized.contains("identity login failed: captcharequired") {
        return String::from("统一认证需要图形验证码，当前密码登录未完成");
    }
    if normalized.contains("identity login failed: sessioninvalid") {
        return String::from("统一认证登录会话已失效，请重新发起登录");
    }
    if normalized.contains("invalidcredentials") {
        return String::from("用户名或密码错误，请检查后重试");
    }
    if normalized.contains("login failed") {
        return String::from("统一认证未通过，具体原因待确认，请查看认证诊断");
    }
    if normalized.contains("verification code was rejected") {
        return String::from("验证码错误，请重试");
    }
    if normalized.contains("second factor")
        || normalized.contains("second-factor")
        || normalized.contains("verification code")
        || normalized.contains("totp")
    {
        return String::from("二次验证暂时无法完成，请稍后重试");
    }
    if normalized.contains("captcha") || normalized.contains("验证码") {
        return String::from("请输入验证码");
    }
    if normalized.contains("did not contain an anchor ticket") {
        return String::from("统一认证成功页未找到服务票据，请稍后重试");
    }
    if normalized.contains("unusable anchor ticket") {
        return String::from("统一认证成功页票据格式异常，请稍后重试");
    }
    if normalized.contains("returned the login page") {
        return String::from("统一认证返回登录页，请检查账号或登录方式");
    }
    if normalized.contains("public key") {
        return String::from("统一认证页面格式已更新，请稍后重试");
    }
    if normalized.contains("learn roaming") && normalized.contains("http request failed") {
        return String::from("学习平台网络连接失败，请稍后重试");
    }
    if normalized.contains("learn course list") && normalized.contains("session expired") {
        return String::from("学习平台服务会话已过期，请重新建立");
    }
    if normalized.contains("learn course list")
        && (normalized.contains("http request failed")
            || normalized.contains("network")
            || normalized.contains("transport"))
    {
        return String::from("学习平台网络连接失败，请稍后重试");
    }
    if normalized.contains("learn course list") {
        return String::from("学习平台课程列表响应未确认，请稍后重试");
    }
    if normalized.contains("learn announcement") && normalized.contains("session expired") {
        return String::from("学习平台服务会话已过期，请重新建立");
    }
    if normalized.contains("learn announcement")
        && (normalized.contains("http request failed")
            || normalized.contains("network")
            || normalized.contains("transport"))
    {
        return String::from("学习平台网络连接失败，请稍后重试");
    }
    if normalized.contains("learn announcement") {
        return String::from("学习平台公告响应未确认，请稍后重试");
    }
    if normalized.contains("learn page") {
        return String::from("学习平台响应格式异常，请稍后重试");
    }
    if normalized.contains("learn session was not confirmed") {
        return String::from("学习平台登录状态未确认，请稍后重试");
    }
    if normalized.contains("learn session did not provide csrf") {
        return String::from("学习平台缺少 CSRF 信息，请稍后重试");
    }
    if normalized.contains("registrar session") && normalized.contains("http request failed") {
        return String::from("教务平台网络连接失败，请稍后重试");
    }
    if normalized.contains("learn") {
        return String::from("学习平台暂时不可用，请稍后重试");
    }
    if normalized.contains("registrar") || normalized.contains("all_zhjw") {
        return String::from("教务服务暂时不可用，请稍后重试");
    }
    if normalized.contains("tunet") || normalized.contains("校园网") {
        return String::from("校园网暂时不可用，请稍后重试");
    }
    if normalized.contains("classroom") || normalized.contains("教室") {
        if normalized.contains("session expired") || normalized.contains("会话已过期") {
            return String::from("教室服务会话已过期，请重新建立");
        }
        if normalized.contains("transport") || normalized.contains("http request failed") {
            return String::from("教室服务网络连接失败，请稍后重试");
        }
        return String::from("教室服务暂时不可用，请稍后重试");
    }
    if normalized.contains("electricity") || normalized.contains("电费") {
        if normalized.contains("session expired") || normalized.contains("会话已过期") {
            return String::from("电费服务会话已过期，请重新建立");
        }
        if normalized.contains("transport") || normalized.contains("http request failed") {
            return String::from("电费服务网络连接失败，请稍后重试");
        }
        return String::from("电费服务暂时不可用，请稍后重试");
    }
    if normalized.contains("info cookie bootstrap did not provide csrf evidence") {
        return String::from("INFO 缺少 CSRF 信息，请稍后重试");
    }
    if normalized.contains("info cookie bootstrap returned http") {
        return String::from("INFO Cookie 初始化响应异常，请稍后重试");
    }
    if normalized.contains("info cookie bootstrap ended at an unexpected path") {
        return String::from("INFO Cookie 初始化路径异常，请稍后重试");
    }
    if normalized.contains("info handoff returned a login page") {
        return String::from("INFO 服务会话已过期，请重新建立");
    }
    if normalized.contains("info handoff did not return an authenticated service page") {
        return String::from("INFO 登录状态未确认，请稍后重试");
    }
    if normalized.contains("info handoff returned http") {
        return String::from("INFO 跳转响应异常，请稍后重试");
    }
    if normalized.contains("info handoff ended outside a safe mapped service path") {
        return String::from("INFO 跳转路径异常，请稍后重试");
    }
    if normalized.contains("info response came from an unexpected origin")
        || normalized.contains("info news response came from an unexpected origin")
    {
        return String::from("INFO 跳转来源异常，请稍后重试");
    }
    if normalized.contains("info news request returned http") {
        return String::from("INFO 新闻接口响应异常，请稍后重试");
    }
    if normalized.contains("info news response ended outside the configured target path") {
        return String::from("INFO 新闻路径异常，请稍后重试");
    }
    if normalized.contains("info news response could not be parsed") {
        return String::from("INFO 新闻响应格式异常，请稍后重试");
    }
    if normalized.contains("info") {
        if normalized.contains("session expired") || normalized.contains("会话已过期") {
            return String::from("INFO 服务会话已过期，请重新建立");
        }
        if normalized.contains("transport") || normalized.contains("http request failed") {
            return String::from("INFO 网络连接失败，请稍后重试");
        }
        return String::from("INFO 服务暂时不可用，请稍后重试");
    }
    if normalized.contains("library") || normalized.contains("图书馆") {
        if normalized.contains("session expired") || normalized.contains("会话已过期") {
            return String::from("图书馆服务会话已过期，请重新建立");
        }
        if normalized.contains("transport") || normalized.contains("http request failed") {
            return String::from("图书馆网络连接失败，请稍后重试");
        }
        return String::from("图书馆服务暂时不可用，请稍后重试");
    }
    if normalized.contains("campus card session probe response is invalid") {
        return String::from("校园卡登录状态未确认，请稍后重试");
    }
    if normalized.contains("campus card session account does not match") {
        return String::from("校园卡账号绑定校验失败，请重新建立");
    }
    if normalized.contains("campus card service returned http status") {
        return String::from("校园卡服务响应异常，请稍后重试");
    }
    if normalized.contains("campus card response came from an unexpected origin")
        || normalized.contains("campus card response ended outside the configured service path")
        || normalized.contains("campus card response used an unexpected redirect")
    {
        return String::from("校园卡跳转校验失败，请稍后重试");
    }
    if normalized.contains("campus card response does not match the expected json protocol")
        || normalized.contains("campus card protocol response could not be parsed")
        || normalized.contains("campus card encrypted failure response is invalid")
    {
        return String::from("校园卡响应格式异常，请稍后重试");
    }
    if normalized.contains("campus card service returned an encrypted failure") {
        return String::from("校园卡服务返回失败，请稍后重试");
    }
    if normalized.contains("campus card") || normalized.contains("校园卡") {
        if normalized.contains("session expired") || normalized.contains("会话已过期") {
            return String::from("校园卡服务会话已过期，请重新建立");
        }
        if normalized.contains("transport") || normalized.contains("http request failed") {
            return String::from("校园卡网络连接失败，请稍后重试");
        }
        return String::from("校园卡服务暂时不可用，请稍后重试");
    }
    if normalized.contains("usereg") || normalized.contains("网络自助") {
        if normalized.contains("session expired") || normalized.contains("会话已过期") {
            return String::from("网络自助服务会话已过期，请重新建立");
        }
        if normalized.contains("transport") || normalized.contains("http request failed") {
            return String::from("网络自助服务网络连接失败，请稍后重试");
        }
        return String::from("网络自助服务暂时不可用，请稍后重试");
    }
    if normalized.contains("unexpected origin") {
        return String::from("统一认证跳转被拒绝，请稍后重试");
    }
    if normalized.contains("redirect chain") {
        return String::from("统一认证跳转被拒绝，请稍后重试");
    }
    if normalized.contains("returned http") {
        return String::from("统一认证服务响应异常，请稍后重试");
    }
    if normalized.contains("transport request failed") {
        return String::from("统一认证网络连接失败，请稍后重试");
    }
    if normalized.contains("request could not be built") {
        return String::from("统一认证请求格式无效，请稍后重试");
    }
    if normalized.contains("sm2")
        || normalized.contains("cryptography")
        || normalized.contains("anchor ticket")
        || normalized.contains("identity login")
        || normalized.contains("identity transport")
        || normalized.contains("identity request")
        || normalized.contains("unexpected origin")
    {
        return String::from("统一认证暂时不可用，请稍后重试");
    }
    if normalized.contains("calendar")
        || normalized.contains("csrf")
        || normalized.contains("course")
        || normalized.contains("todo")
    {
        return String::from("校园数据服务暂时不可用，请稍后重试");
    }
    String::from("请求未完成，原因尚未确认，请重试")
}

fn session_state_name(state: ServiceSessionState) -> &'static str {
    match state {
        ServiceSessionState::Anonymous => "signed_out",
        ServiceSessionState::Authenticating => "authenticating",
        ServiceSessionState::RequiresSecondFactor => "requires_second_factor",
        ServiceSessionState::Authenticated => "authenticated",
        ServiceSessionState::Expired => "expired",
    }
}

fn second_factor_method_name(method: &SecondFactorMethod) -> &'static str {
    match method {
        SecondFactorMethod::Mobile => "mobile",
        SecondFactorMethod::Sms => "sms",
        SecondFactorMethod::Totp => "totp",
        SecondFactorMethod::Wechat => "wechat",
    }
}

fn trusted_device_status_name(status: TrustedDeviceStatus) -> &'static str {
    match status {
        TrustedDeviceStatus::Saved => "saved",
        TrustedDeviceStatus::LimitReached => "limit_reached",
        TrustedDeviceStatus::Rejected => "rejected",
        TrustedDeviceStatus::InvalidResponse => "invalid_response",
        TrustedDeviceStatus::RequestFailed => "request_failed",
    }
}

impl CampusRuntime {
    pub(crate) fn shared_transport(&self) -> crate::CampusHttpTransport {
        self.identity.transport().clone()
    }

    pub(crate) fn learn_write_context(
        &self,
    ) -> Option<(crate::learn_write::LearnWriteAdapter, crate::session::BoundCsrfToken)> {
        let source = self.learn_source.as_ref()?;
        let csrf = source.learn_csrf.clone()?;
        let adapter = crate::learn_write::LearnWriteAdapter::new(
            source.learn().clone(),
            source.registrar().transport().clone(),
        );
        let adapter = match source.learn_csrf_parameter.as_deref() {
            Some(param) => adapter.with_csrf_parameter(param).ok()?,
            None => adapter,
        };
        Some((adapter, csrf))
    }

    pub(crate) fn library_room_write_adapter(
        &self,
    ) -> Result<
        crate::library_room_write::LibraryRoomWriteAdapter,
        crate::library_room_write::LibraryRoomWriteError,
    > {
        let Some(adapter) = self.library_room_adapter.as_ref() else {
            return Err(crate::library_room_write::LibraryRoomWriteError::SessionExpired);
        };
        let config = crate::library_room_read::LibraryRoomAdapterConfig::new(adapter.base_url().as_str())
            .map_err(|_| crate::library_room_write::LibraryRoomWriteError::InvalidBaseUrl)?;
        crate::library_room_write::LibraryRoomWriteAdapter::try_with_transport(
            config,
            adapter.transport().clone(),
        )
    }

    pub(crate) fn sports_adapter(&self) -> Option<&crate::sports_read::SportsAdapter> {
        self.sports_adapter.as_ref()
    }

    pub(crate) fn program_adapter(&self) -> Option<&crate::program_read::ProgramAdapter> {
        self.program_adapter.as_ref()
    }
}
