//! ThuKit Rust SDK and campus protocol library.
//!
//! Organized into domain modules (`core`, `auth`, `runtime`, `services`) with
//! the curated public `sdk` facade and optional Flutter Rust Bridge adapter
//! (`sdk_api`).

#![allow(unknown_lints)]
#![allow(unexpected_cfgs)]
#![recursion_limit = "256"]

#[cfg(feature = "ffi-bridge")]
#[rustfmt::skip]
mod frb_generated;

pub mod auth;
pub mod core;
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub mod runtime;
pub mod sdk;
pub mod sdk_api;
pub mod services;

/// Backwards-compatible alias for `crate::runtime`.
pub use runtime as api;

// Re-export domain modules at crate root to preserve compatibility for
// internal imports, `sdk_api`, `frb_generated`, `tests/`, and `examples/`.
pub use auth::auth_client;
pub use auth::identity;
pub use auth::identity_client;
pub use auth::identity_crypto;
pub use auth::identity_execution;
pub use auth::identity_session;
pub use auth::network;
pub use auth::session;
pub use auth::tunet;
pub use auth::tunet_auth;
pub use auth::tunet_client;
pub use auth::usereg;
pub use auth::usereg_adapter;
pub use auth::usereg_client;
pub use auth::webview_session;
pub use auth::webvpn_identity;
pub use core::cache;
pub use core::capabilities;
pub use core::client;
pub use core::client_cached;
pub use core::client_extra;
pub use core::domain;
pub use core::error;
pub use core::protocol;
pub use core::read;
pub use core::service_cache;
pub use core::service_catalog;
pub use core::telemetry;
pub use core::transport;
pub use services::campus::campus_bus_read;
pub use services::campus::campus_extras_read;
pub use services::campus::career_read;
pub use services::campus::cloud_read;
pub use services::campus::cloud_sync;
pub use services::campus::cloud_write;
pub use services::campus::hospital_medicine_read;
pub use services::campus::laundry_api;
pub use services::campus::mail_read;
pub use services::campus::mail_write;
pub use services::campus::phonebook_read;
pub use services::campus::physical_exam_read;
pub use services::campus::self_service;
pub use services::campus::sports_read;
pub use services::campus::sports_write;
pub use services::campus::washer_read;
pub use services::campus::water_read;
pub use services::finance::bank_read;
pub use services::finance::campus_card_adapter;
pub use services::finance::campus_card_api;
pub use services::finance::campus_card_read;
pub use services::finance::campus_card_write;
pub use services::finance::dorm_electricity_read;
pub use services::finance::dorm_password_write;
pub use services::finance::ecollection_read;
pub use services::finance::electricity_api;
pub use services::finance::invoice_read;
pub use services::info::campus_live;
pub use services::info::hall_read;
pub use services::info::info;
pub use services::info::info_client;
pub use services::info::info_department;
pub use services::info::info_events;
pub use services::info::info_extras_read;
pub use services::info::info_news;
pub use services::info::info_portal_apps;
pub use services::info::info_profile_enrichment;
pub use services::info::info_service_hall;
pub use services::info::info_session;
pub use services::info::info_workbench;
pub use services::info::news;
pub use services::info::overview_api;
pub use services::info::service_hall;
pub use services::learn::learn;
pub use services::learn::learn_announcements;
pub use services::learn::learn_api;
pub use services::learn::learn_client;
pub use services::learn::learn_ics;
pub use services::learn::learn_session;
pub use services::learn::learn_todos;
pub use services::learn::learn_write;
pub use services::library::discover_lib_read;
pub use services::library::library_api;
pub use services::library::library_read;
pub use services::library::library_room_read;
pub use services::library::library_room_write;
pub use services::library::library_traffic_read;
pub use services::library::library_write;
pub use services::library::reserves_read;
pub use services::registrar::assessment_read;
pub use services::registrar::calendar_api;
pub use services::registrar::classroom_read;
pub use services::registrar::classrooms_api;
pub use services::registrar::course_selection_read;
pub use services::registrar::program_read;
pub use services::registrar::registrar;
pub use services::registrar::registrar_academic;
pub use services::registrar::registrar_api;
pub use services::registrar::registrar_client;
pub use services::registrar::registrar_session;
pub use services::registrar::school_calendar;
pub use services::registrar::teaching_study_room;
pub use services::registrar::xjgfwxx_read;
pub use services::registrar::yuketang_read;

pub(crate) use auth::network_profile_store;
pub(crate) use auth::portal_resume;
pub(crate) use auth::session_persistence;
pub(crate) use auth::webvpn_url;
pub(crate) use core::credential_store;
pub(crate) use core::error_legacy;
pub(crate) use core::error_sdk;
pub(crate) use core::live_validation;
pub(crate) use core::money;
pub(crate) use core::request_gate;
pub(crate) use services::campus::captcha_image;
pub(crate) use services::info::campus_html;
pub(crate) use services::info::thos;
pub(crate) use services::learn::learn_discussions;
pub(crate) use services::learn::learn_file_download;
pub(crate) use services::learn::learn_files;
pub(crate) use services::learn::learn_homework;
pub(crate) use services::registrar::course_score;

// FRB 2.13 emits one newer lint name; keep older supported Rust toolchains
// quiet while leaving the generated file itself untouched.



pub use error::{Error, ErrorCode, Service};

pub use api::academic::{CampusGradeDto, CampusGradeReportDto};
pub use api::campus::{
    CampusOverviewDto, CampusOverviewFacadeDto, CampusOverviewResolver,
    CampusOverviewSectionErrorsDto, CampusScheduleDto, CampusSemesterScheduleDto, CampusTodoDto,
};
pub use api::runtime::{
    BankPaymentLedgerResultDto, BankReceiptDto, BankReceiptMonthDto, CacheTtlConfig,
    CampusCardTransactionsResultDto, CampusRuntime, CampusRuntimeStatusDto, ClassroomBuildingDto,
    MAX_CACHE_TTL_SECS, MIN_CACHE_TTL_SECS,
    ClassroomBuildingsResultDto, ClassroomStateDto, ClassroomStateResultDto,
    ElectricityPaymentHistoryDto, ElectricityPaymentHistoryResultDto, ElectricityPaymentRecordDto,
    ElectricityRemainderDto, GraduateIncomeRecordDto, GraduateIncomeResultDto, UseregCaptchaDto,
    create_runtime,
};
pub use api::runtime::{
    InfoNewsAttachmentDto, InfoNewsDetailDto, InfoNewsDetailResultDto, InfoNewsItemDto,
    InfoNewsPageDto, LearnAnnouncementDto, LearnCourseListDto, LibraryAreaTreeResultDto,
    LibraryDaySegmentsResultDto,
};
pub use api::service_catalog::{
    ServiceCapabilityMetadataDto, ServiceCatalogDto, ServiceCatalogEntryDto,
    ServicePresentationDto, list_service_catalog,
};
pub use assessment_read::{
    ASSESSMENT_LIST_PATH, ASSESSMENT_MAX_SCORE, ASSESSMENT_MIN_SCORE, ASSESSMENT_NOT_OPEN_MARKER,
    ASSESSMENT_SUBMIT_PATH, ASSESSMENT_WEBVPN_TARGET, AssessmentAdapter, AssessmentAdapterConfig,
    AssessmentAdapterError, AssessmentAnswers, AssessmentBusinessProof, AssessmentEvaluation,
    AssessmentForm, AssessmentFormView, AssessmentInputError, AssessmentItem, AssessmentList,
    AssessmentListRows, AssessmentMethod, AssessmentOperation, AssessmentParseError,
    AssessmentPerson, AssessmentPersonAnswers, AssessmentPersonRole, AssessmentPersonView,
    AssessmentProfile, AssessmentQuestionAnswer, AssessmentQuestionView, AssessmentRead,
    AssessmentRef, AssessmentRequestPlan, AssessmentRow, AssessmentSessionPrerequisite,
    parse_assessment_list_html,
};
pub use bank_read::{
    BANK_SEARCH_PATH, BANK_WEBVPN_TARGET, BankLedger, BankPaymentAdapter, BankPaymentAdapterConfig,
    BankPaymentAdapterError, BankPaymentBusinessProof, BankPaymentLedger, BankPaymentMethod,
    BankPaymentOperation, BankPaymentParseError, BankPaymentProfile, BankPaymentRead,
    BankPaymentRequestPlan, BankReceiptMonth, BankReceiptRow, BankSessionPrerequisite,
    FOUNDATION_BANK_SEARCH_PATH, FOUNDATION_BANK_WEBVPN_TARGET, GRADUATE_INCOME_PAGE_SIZE,
    GRADUATE_INCOME_PATH, GRADUATE_INCOME_WEBVPN_TARGET, GraduateIncomeAdapter,
    GraduateIncomeAdapterError, GraduateIncomeBusinessProof, GraduateIncomeOperation,
    GraduateIncomePage, GraduateIncomeParseError, GraduateIncomeProfile, GraduateIncomeRead,
    GraduateIncomeRecord, GraduateIncomeRequestPlan, parse_bank_receipts_html,
    parse_bank_years_html, parse_graduate_income_json,
};
pub use cache::{CacheError, JsonCacheEnvelope, JsonFileCache};
pub use campus_card_adapter::{
    CampusCardAdapterConfig, CampusCardAdapterError, CampusCardClient, CampusCardSession,
    CampusCardSsoProfile,
};
pub use campus_card_read::{
    CampusCardAccount, CampusCardAccountBinding, CampusCardDate, CampusCardParseError,
    CampusCardReadProfile, CampusCardRequestError, CampusCardRequestPlan, CampusCardTransaction,
    CampusCardTransactionQuery, CampusCardTransactionReport, parse_card_account_response,
    parse_card_transactions_response,
};
pub use campus_card_write::{
    CARD_BANK_TOPUP_PATH, CARD_CANCEL_LOSS_PATH, CARD_CHANGE_PASSWORD_PATH, CARD_MODIFY_LIMIT_PATH,
    CARD_QR_TOPUP_PATH, CARD_QR_TOPUP_WEBVIEW_URL, CARD_REPORT_LOSS_PATH, CampusCardSecret, CampusCardWriteBody,
    CampusCardWriteMethod, CampusCardWriteOperation, CampusCardWriteOutcome, CampusCardWritePlan,
    CampusCardWriteProfile, CampusCardWriteRequestError, CampusCardWriteSessionPrerequisite,
    MAX_CARD_LIMIT_CENTS, MAX_CARD_SECRET_CHARS, MAX_CARD_TOPUP_CENTS, MIN_CARD_TOPUP_CENTS,
};
pub use campus_live::{
    CampusLiveConfig, CampusLiveDataSource, CampusTodoSource, DynCampusTodoSource,
    UnavailableTodoSource, map_calendar_records, map_learn_courses,
};
pub use classroom_read::{
    CLASSROOM_LIST_PATH, CLASSROOM_LIST_QUERY, CLASSROOM_ROAM_SELECTOR, CLASSROOM_STATE_PATH,
    CLASSROOM_STATUS_SLOT_COUNT, ClassroomAdapterConfig, ClassroomAdapterError, ClassroomBuilding,
    ClassroomBuildingList, ClassroomBusinessFailure, ClassroomHttpMethod, ClassroomOperation,
    ClassroomParseError, ClassroomReadAdapter, ClassroomReadProfile, ClassroomRequestError,
    ClassroomRequestPlan, ClassroomSessionPrerequisite, ClassroomSessionProof, ClassroomSlotStatus,
    ClassroomState, ClassroomStateResult, gb2312_percent_encode,
};
pub use client::{
    Client, ClientBuilder, ClientCachePolicy, CredentialStoragePolicy, IdentityLoginOutcome,
    IdentityLoginRequest, IdentitySessionStoragePolicy, LoginStage, ServiceHallClient,
};
pub use course_score::CourseScore;
pub use domain::*;
pub use dorm_electricity_read::{
    DormElectricityAdapter, DormElectricityAdapterConfig, DormElectricityAdapterError,
    DormElectricityMethod, DormElectricityOperation, DormElectricityParseError,
    DormElectricityProfile, DormElectricityRequestPlan, DormElectricitySessionPrerequisite,
    ELECTRICITY_PAYMENT_HISTORY_PATH, ELECTRICITY_RECHARGE_WEBVIEW_URL, ELECTRICITY_REMAINDER_PATH, ELECTRICITY_WEBVPN_TARGET,
    ElectricityPaymentHistory, ElectricityPaymentRecord, ElectricityRemainder,
    parse_electricity_payment_history_html, parse_electricity_remainder_html,
};
pub use dorm_password_write::{
    DORM_CHANGE_PASSWORD_ANCHOR, DORM_CHANGE_PASSWORD_CONFIRM_FIELD,
    DORM_CHANGE_PASSWORD_EVENT_TARGET, DORM_CHANGE_PASSWORD_NEW_FIELD,
    DORM_CHANGE_PASSWORD_OLD_FIELD, DORM_CHANGE_PASSWORD_PATH, DORM_CHANGE_PASSWORD_WEBVPN_TARGET,
    DormPassword, DormPasswordFormState, DormPasswordParseError, DormPasswordRequestError,
    DormPasswordWriteAdapter, DormPasswordWriteAdapterConfig, DormPasswordWriteAdapterError,
    DormPasswordWriteMethod, DormPasswordWriteOperation, DormPasswordWriteOutcome,
    DormPasswordWritePlan, DormPasswordWriteProfile, DormPasswordWriteSessionPrerequisite,
    MAX_DORM_PASSWORD_CHARS, classify_dorm_password_write, parse_change_password_form,
};
pub use error::{DomainError, ServiceError};
pub use identity::TrustedDeviceProfile;
pub use identity_client::{
    CsrfEvidence as IdentityCsrfEvidence, FailureEvidenceSource, FormValue, IdentityClient,
    IdentityClientConfig, IdentityClientError, LoginFailureEvidence, LoginFailureMarker,
    LoginFailureReason, LoginFailureTextMarker, LoginFormInput, LoginPageEvidence,
    LoginPageRequestPlan, LoginResponseClassification, LoginSubmissionRequestPlan,
    MultipartBoundaryPlan, MultipartLoginRequestPlan, PasswordInput, TrustedDeviceField,
    TrustedDeviceInput, TrustedDeviceRequestPlan, UrlEncodedField, UrlEncodedLoginForm,
    UrlEncodedLoginRequestPlan, UrlEncodedSecondAuthForm, UrlEncodedTrustedDeviceForm,
};
pub use identity_crypto::{Sm2PasswordError, encrypt_password};
pub use identity_execution::{
    IdentityExecutionClient, IdentityExecutionError, IdentityHttpResponse,
};
pub use identity_session::{
    IdentitySecondFactorChallenge, IdentitySessionError, IdentitySessionOrchestrator,
    IdentitySessionOutcome, IdentitySessionResult, TrustedDeviceOptions, TrustedDeviceResult,
    TrustedDeviceStatus,
};
pub use info::{
    InfoError, InfoParameterEncoding, InfoPortalProfile, InfoPortalRequestPlan, InfoPortalResponse,
    OpaqueUrl, WebVpnUrl, extract_roaming_url, parse_online_app_redirect,
};
pub use info_client::{
    InfoClient, InfoClientConfig, InfoClientError, InfoHtmlClassification, InfoHtmlEvidence,
    InfoHtmlSignal, InfoHttpResponse, InfoRequestPlan, InfoResponseClassification,
};
pub use info_news::{
    NewsAttachment, NewsChannelId, NewsDetail, NewsFeedKind, NewsItem, NewsLink, NewsOperation,
    NewsPage, NewsParameterPlacement, NewsParseError, NewsParseOutcome, NewsProfile,
    NewsProfileError, NewsRequestPlan, NewsSearchInput, NewsSubscriptionDraft, NewsWriteOutcome,
    parse_news_detail, parse_news_list, parse_news_page, parse_news_search,
};
pub use info_profile_enrichment::{
    AUTHWEB_ACCOUNT_SETTINGS_PATH, AUTHWEB_ROAMING_PATH, AuthWebAccountProfile,
    IC_CARD_PICTURE_PATH, IcCardAvatar, MAX_IC_CARD_AVATAR_BYTES, academic_stage_from_label,
    infer_academic_stage_label, is_sensitive_raw_profile_key, mask_phone_number,
    parse_authweb_account_settings_html,
};
pub use info_session::{
    InfoSessionAdapter, InfoSessionError, InfoSessionResult, InfoUserProfile, InfoWebVpnConfig,
    extract_app_redirect_yyfw_id, parse_portal_user_profile,
};
pub use invoice_read::{
    INVOICE_DOCUMENT_PATH, INVOICE_LIST_PATH, INVOICE_PAGE_SIZE, INVOICE_ROAM_AUTH_PATH,
    INVOICE_WEBVPN_TARGET, InvoiceAdapter, InvoiceAdapterConfig, InvoiceAdapterError,
    InvoiceBusinessProof, InvoiceDocument, InvoiceDocumentRead, InvoiceListFilter, InvoiceListRows, InvoiceMethod,
    InvoiceOperation, InvoicePage, InvoicePageRead, InvoiceParseError, InvoiceProfile,
    InvoiceRecord, InvoiceRef, InvoiceRequestPlan, InvoiceRow, InvoiceSessionPrerequisite,
    MAX_INVOICE_PAGE, handoff_ticket, parse_invoice_list_json,
};
pub use learn::{
    DEFAULT_ROAMING_ENTRY_PATH, LearnCourseRequest, LearnError, LearnProfile, LearnRoamingRequest,
};
pub use learn_announcements::{
    LearnAnnouncement, LearnAnnouncementBucket, LearnAnnouncementConfig, LearnAnnouncementError,
    LearnAnnouncementParseError, LearnAnnouncementRequestMethod, LearnAnnouncementRequestPlan,
    LearnAnnouncementSource, STUDENT_ACTIVE_PATH, STUDENT_EXPIRED_PATH, parse_announcement_list,
};
pub use learn_client::{
    CourseJsonError, CsrfEvidence, CsrfParseError, CsrfSource, LearnClient, LearnClientConfig,
    LearnClientError, LearnCourseHomeRequestPlan, LearnCourseListRequestPlan, LearnCourseRecord,
    LearnHtmlResponse, LearnHttpResponse, LearnPageClassification, LearnRequestMethod,
    LearnRoamingQuery, LearnRoamingRequestPlan, LoginExpiredEvidence, LoginExpiredSignal,
    extract_csrf, extract_csrf_with_field, parse_course_record, parse_course_records,
};
pub use learn_session::{
    LearnSessionError, LearnSessionOrchestrator, LearnSessionResult, bind_identity_ticket,
};
pub use learn_todos::{
    HomeworkBucket, LearnHomeworkRecord, LearnTodoConfig, LearnTodoParseError, LearnTodoSource,
    parse_homework_list,
};
pub use library_read::{
    LibraryArea, LibraryAreaTree, LibraryDaySegment, LibraryDaySegments, LibraryReadParseError,
    LibraryReadProfile, LibraryReadRequestPlan, LibrarySeat, LibrarySeatAvailability,
    LibrarySocketState, LibrarySocketStatusAdapter, LibrarySocketStatusRecord,
    LibrarySocketStatusRecordDto, LibrarySocketStatuses, LibrarySocketStatusesDto, parse_area_tree,
    parse_day_segments, parse_seat_availability, parse_socket_status,
};
pub use library_room_read::{
    LIBRARY_ROOM_AVAILABILITY_PATH, LIBRARY_ROOM_CATALOG_PATH, LIBRARY_ROOM_MAX_WINDOW_DAYS,
    LIBRARY_ROOM_RECORDS_PATH, LIBRARY_ROOM_SEARCH_MEMBERS_PATH, LIBRARY_ROOM_USER_INFO_PATH,
    LIBRARY_ROOM_WEBVPN_TARGET, LibraryRoom, LibraryRoomAccountProfile, LibraryRoomAdapter,
    LibraryRoomAdapterConfig, LibraryRoomAdapterError, LibraryRoomAvailability,
    LibraryRoomBusinessProof, LibraryRoomCatalog, LibraryRoomCatalogRead, LibraryRoomKind,
    LibraryRoomMember, LibraryRoomMemberCandidate, LibraryRoomMethod, LibraryRoomOperation,
    LibraryRoomParseError, LibraryRoomProfile, LibraryRoomRecord, LibraryRoomRecordsRead,
    LibraryRoomRequestPlan, LibraryRoomSessionPrerequisite, LibraryRoomSlot,
    parse_library_room_availability_json, parse_library_room_catalog_json,
    parse_library_room_member_candidates_json, parse_library_room_records_json,
};
pub use library_write::{
    LIBRARY_BOOK_PATH_PREFIX, LIBRARY_BOOK_PATH_SUFFIX, LIBRARY_BOOKING_RECORD_PATH,
    LIBRARY_CANCEL_BOOKING_PATH_PREFIX, LibraryAccessToken, LibraryBookingRecord,
    LibraryBookingRecords, LibrarySocketWriteAdapter, LibrarySocketWritePlan,
    LibrarySocketWriteProfile, LibraryWriteAdapter, LibraryWriteMethod, LibraryWriteOperation,
    LibraryWriteOutcome, LibraryWriteParseError, LibraryWritePlan, LibraryWriteProfile,
    LibraryWriteSessionPrerequisite, classify_library_write, classify_socket_write,
    extract_access_token, parse_booking_records,
};
pub use physical_exam_read::{
    PHYSICAL_EXAM_PATH, PHYSICAL_EXAM_QUERY, PHYSICAL_EXAM_WEBVPN_TARGET, PhysicalExamAdapter,
    PhysicalExamAdapterConfig, PhysicalExamAdapterError, PhysicalExamBusinessProof,
    PhysicalExamItem, PhysicalExamItems, PhysicalExamMethod, PhysicalExamOperation,
    PhysicalExamParseError, PhysicalExamProfile, PhysicalExamRead, PhysicalExamReport,
    PhysicalExamRequestPlan, PhysicalExamSessionPrerequisite, parse_physical_exam_json,
};
pub use program_read::{
    CourseCompletion, CourseFull, CourseSetCompletion, CourseSetFull, CourseSetKind, CourseState,
    FullProgram, FullProgramRead, PROGRAM_COMPLETION_PATH, PROGRAM_COMPLETION_QUERY,
    PROGRAM_FULL_PATH, PROGRAM_FULL_QUERY_PREFIX, PROGRAM_LIST_PATH, PROGRAM_LIST_QUERY,
    PROGRAM_WEBVPN_TARGET, ProgramAdapter, ProgramAdapterConfig, ProgramAdapterError,
    ProgramBusinessProof, ProgramCompletion, ProgramCompletionRead, ProgramMethod,
    ProgramOperation, ProgramParseError, ProgramPlanIdError, ProgramProfile, ProgramRequestPlan,
    ProgramSessionPrerequisite, parse_full_program_html, parse_program_completion_html,
    parse_program_plan_id_html,
};
pub use protocol::*;
pub use registrar::{
    CalendarWindow, RegistrarCalendarRequest, RegistrarError, RegistrarProfile,
    split_calendar_range,
};
pub use registrar_academic::{
    GRADES_PATH, RegistrarCourseGrade, RegistrarGradeField, RegistrarGradeReport,
    RegistrarGradesAuthentication, RegistrarGradesParseError, RegistrarGradesProfile,
    RegistrarGradesProfileError, RegistrarGradesRequest, RegistrarGradesSource,
    RegistrarQueryParameter,
    RegistrarRequestMethod, UndergraduateReportKind, parse_grades_html,
};
pub use registrar_client::{
    AllZhjwTicketExchangePlan, AllZhjwTicketProfile, AllZhjwTicketResponseError,
    ParameterPlacement, RegistrarCalendarProfile, RegistrarCalendarRecord,
    RegistrarCalendarRequestPlan, RegistrarClient, RegistrarClientConfig, RegistrarClientError,
    RegistrarEvent, RegistrarExamError, RegistrarExamHttpResponse, RegistrarExamRecord,
    RegistrarExamRecordSource, RegistrarExamStage, RegistrarLoginProfile,
    RegistrarLoginRequestPlan, RegistrarPayloadError, RegistrarStageCalendarProfile,
    RegistrarVerifiedExamPageProfile, RegistrarVerifiedExamPageRequest, decode_calendar_jsonp,
    parse_all_zhjw_ticket_response, parse_verified_exam_page_html,
    parse_verified_exam_page_response,
};
pub use registrar_session::{
    RegistrarSessionError, RegistrarSessionOrchestrator, RegistrarSessionResult,
};
pub use reserves_read::{
    MAX_RESERVES_PAGE, RESERVES_DETAIL_PATH, RESERVES_LOGIN_MARKER, RESERVES_SEARCH_PATH,
    RESERVES_WEBVPN_TARGET, ReservesAdapter, ReservesAdapterConfig, ReservesAdapterError,
    ReservesBook, ReservesBookDetail, ReservesBusinessProof, ReservesChapter, ReservesDetailRead,
    ReservesMethod, ReservesOperation, ReservesParseError, ReservesProfile, ReservesRef,
    ReservesRequestPlan, ReservesSearch, ReservesSearchRead, ReservesSearchRow, ReservesSearchRows,
    ReservesSessionPrerequisite, encode_book_name, parse_reserves_detail_html,
    parse_reserves_search_html,
};
pub use thos::{
    THOS_WEBVIEW_ORIGIN, ThosServiceFilter, build_services_page_params, filter_thos_services,
    thos_service_webview_url,
};
pub use service_catalog::{
    ALL_CAMPUS_WEBVIEW_FLOWS, ALL_CATALOG_SERVICE_IDS, AuthenticationRequirement,
    CANONICAL_WEBVIEW_ENTRIES, CampusWebViewEntry, CampusWebViewFlow, CapabilityAccess,
    CatalogServiceId, STANDARD_SERVICE_DEFINITIONS, ServiceAvailability, ServiceCapabilities,
    ServiceCapability, ServiceCapabilityMetadata, ServiceCatalog, ServiceCatalogEntry,
    ServiceCategory, ServiceDefinition, ServicePresentation, canonical_webview_entries,
    canonical_webview_entry, canonical_webview_entry_by_key, canonical_webview_url,
};
pub use services::{
    CampusDataSource, CampusOverviewSectionErrors, CampusOverviewSections, DynCampusDataSource,
    InMemoryCampusService, InMemoryData,
};
pub use session::{
    BoundCsrfToken, BoundServiceTicket, ServiceSessionStateMachine, SessionCoordinator,
    SessionCredentialKind, SessionError, SessionRegistry, SessionRegistrySnapshot, SessionSnapshot,
    SessionTransition,
};
pub use sports_read::{
    PAID_METHOD, SPORTS_BOOK_PATH, SPORTS_DETAIL_PATH, SPORTS_MAPPING_TOKEN, SPORTS_PAY_PATH,
    SPORTS_WEBVPN_TARGET, SportsAdapter, SportsAdapterConfig, SportsAdapterError,
    SportsBusinessProof, SportsLimits, SportsMethod, SportsOperation, SportsParseError,
    SportsProfile, SportsRecordsRead, SportsRequest, SportsReservationRecord, SportsResource,
    SportsResources, SportsResourcesRead, SportsSessionPrerequisite, parse_sports_limits_html,
    parse_sports_paid_records_html, parse_sports_phone_body, parse_sports_resources_html,
    parse_sports_unpaid_records_html,
};
pub use sports_write::{
    MAX_SPORTS_CAPTCHA_CHARS, MAX_SPORTS_HASH_CHARS, MAX_SPORTS_RECEIPT_CHARS,
    SPORTS_BOOK_ACTION_PATH, SPORTS_CAPTCHA_PATH, SPORTS_MAKE_ORDER_PATH, SPORTS_MAKE_ORDER_QUERY,
    SPORTS_MAKE_PAYMENT_PATH, SPORTS_MAX_SINGLE_PAYMENT_COST, SPORTS_PAYMENT_ACTION_PATH,
    SPORTS_PAYMENT_CHECK_PATH, SPORTS_PAYMENT_HOST, SPORTS_PAYMENT_MAPPING_TOKEN,
    SPORTS_UNSUBSCRIBE_QUERY, SPORTS_UPDATE_PHONE_ACCOUNT_PARAM, SPORTS_UPDATE_PHONE_QUERY_PREFIX,
    SportsCaptcha, SportsCaptchaCode, SportsPhone, SportsWriteAdapter, SportsWriteAdapterError,
    SportsWriteError, SportsWriteMethod, SportsWriteOperation, SportsWriteOutcome, SportsWritePlan,
    SportsWriteProfile, SportsWriteSessionPrerequisite, VALID_RECEIPT_TITLES,
    classify_order_answer, classify_unconfirmed_only, receipt_title_is_valid,
};
pub use transport::{CampusHttpTransport, TransportError};
pub use tunet_auth::{
    SrunLoginError, SrunLoginMaterial, SrunPasswordDigestScheme, build_srun_login_material,
    srun_request_n, srun_request_type,
};
pub use tunet_client::{
    TunetChallenge, TunetClient, TunetClientConfig, TunetClientError, TunetExtraParams,
    TunetRequestPlan, TunetStatusEncoding, TunetStatusRecord, TunetStatusSignal,
    parse_challenge_response, parse_status_response,
};
pub use usereg::{
    UseregCertificationInput, UseregCertificationType, UseregCsrfToken, UseregDeviceTarget,
    UseregError, UseregFieldProfile, UseregHttpMethod, UseregLoginCredentials, UseregOperation,
    UseregPaths, UseregProfile, UseregRequestPlan,
};
pub use usereg_adapter::{
    UseregAdapter, UseregAdapterError, UseregAuthenticationResult, UseregAuthenticationState,
    UseregCaptchaImage, UseregCaptchaMetadata, UseregLoginPage, UseregValidationOutcome,
    UseregValidationResult,
};
pub use usereg_client::{
    UseregClient, UseregClientConfig, UseregClientError, UseregCsrfEvidence, UseregCsrfParseError,
    UseregExecutionPlan, UseregHtmlEvidence, UseregHtmlSignal, UseregHttpResponse,
    UseregMappedResponse, UseregPageClassification, extract_csrf as extract_usereg_csrf,
    extract_csrf_with_field as extract_usereg_csrf_with_field,
};
pub use webvpn_identity::{
    WebVpnIdentityBootstrap, WebVpnIdentityBootstrapper, WebVpnIdentityConfig, WebVpnIdentityError,
};
pub use webview_session::{
    WebViewCookieDto, WebViewSessionHandoffDto, build_webview_session_handoff,
    extract_webview_cookies, validate_webview_target_url,
};


pub use teaching_study_room::{
    DEFAULT_TEACHING_STUDY_ROOM_BASE_URL, TEACHING_STUDY_ROOM_API_PREFIX,
    TEACHING_STUDY_ROOM_CAS_APP_ID, TeachingStudyRoomAdapter, TeachingStudyRoomAddReserveRequest,
    TeachingStudyRoomError, TeachingStudyRoomItem, TeachingStudyRoomReservation,
    TeachingStudyRoomScene, TeachingStudyRoomSlot, TeachingStudyRoomWriteReceipt,
};
