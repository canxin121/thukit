//! A transport-free catalog of THYou services.
//!
//! The catalog is an application-facing model.  It describes what a service
//! is, how the UI should present it, what operations it advertises, and its
//! current coarse availability state.  It deliberately has no endpoint,
//! request, cookie, ticket, CSRF, password, or HTML field.  Protocol clients
//! can update an entry's availability without making their wire details part
//! of the catalog contract.
//!
//! [`CatalogServiceId`] is intentionally separate from the session-bound
//! `protocol::ServiceId`.  The latter is used to bind credentials and session
//! state; this type is allowed to include user-facing services that do not yet
//! have a session adapter, such as the library and campus-card services.

use core::fmt;

/// Stable IDs for services known to the application catalog.
///
/// The `as_str` values are persistence and bridge keys.  They must not be
/// renamed for a visual refresh; add a migration when a key ever needs to be
/// retired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub enum CatalogServiceId {
    Identity,
    Learn,
    Registrar,
    Info,
    Classroom,
    Electricity,
    Usereg,
    Tunet,
    Library,
    CampusCard,
}

/// Stable catalog order and complete ID set.
pub const ALL_CATALOG_SERVICE_IDS: &[CatalogServiceId] = &[
    CatalogServiceId::Identity,
    CatalogServiceId::Learn,
    CatalogServiceId::Registrar,
    CatalogServiceId::Info,
    CatalogServiceId::Classroom,
    CatalogServiceId::Electricity,
    CatalogServiceId::Usereg,
    CatalogServiceId::Tunet,
    CatalogServiceId::Library,
    CatalogServiceId::CampusCard,
];

impl CatalogServiceId {
    /// Returns the stable machine-readable key used at the application
    /// boundary.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Learn => "learn",
            Self::Registrar => "registrar",
            Self::Info => "info",
            Self::Classroom => "classroom",
            Self::Electricity => "electricity",
            Self::Usereg => "usereg",
            Self::Tunet => "tunet",
            Self::Library => "library",
            Self::CampusCard => "campus_card",
        }
    }

    /// Whether this ID represents an infrastructure service rather than a
    /// normal page in the service grid.
    pub const fn is_infrastructure(self) -> bool {
        matches!(self, Self::Identity)
    }
}

impl fmt::Display for CatalogServiceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Stable high-level grouping used for navigation and filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub enum ServiceCategory {
    Identity,
    Learning,
    Academic,
    Information,
    Campus,
    Network,
    Library,
    CampusCard,
}

impl ServiceCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Learning => "learning",
            Self::Academic => "academic",
            Self::Information => "information",
            Self::Campus => "campus",
            Self::Network => "network",
            Self::Library => "library",
            Self::CampusCard => "campus_card",
        }
    }

    /// Translation key for a category label.  The UI owns localization and
    /// does not need to infer labels from a protocol endpoint.
    pub const fn display_name_key(self) -> &'static str {
        match self {
            Self::Identity => "service_category.identity",
            Self::Learning => "service_category.learning",
            Self::Academic => "service_category.academic",
            Self::Information => "service_category.information",
            Self::Campus => "service_category.campus",
            Self::Network => "service_category.network",
            Self::Library => "service_category.library",
            Self::CampusCard => "service_category.campus_card",
        }
    }
}

/// Stable presentation metadata.  `icon_key` is a semantic key resolved by
/// Flutter/Forui; it is not a platform-specific icon object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServicePresentation {
    pub display_name: &'static str,
    pub display_name_key: &'static str,
    pub icon_key: &'static str,
}

/// Coarse status safe to expose at the application boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ServiceAvailability {
    /// No adapter has reported a state yet.
    #[default]
    Unknown,
    /// The service can currently perform its advertised operations.
    Available,
    /// The service exists but needs the user to authenticate first.
    RequiresAuthentication,
    /// The user's identity session is available, but this service still needs
    /// its own handoff/session proof before it can be used.
    RequiresServiceSession,
    /// The service has a separate account or network login boundary.
    RequiresIndependentLogin,
    /// The service is waiting for a second-factor step.
    RequiresSecondFactor,
    /// Some operations may work, but the service has a known limitation.
    Degraded,
    /// The service is configured but cannot currently be used.
    Unavailable,
    /// No adapter or deployment configuration is available yet.
    NotConfigured,
}

impl ServiceAvailability {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Available => "available",
            Self::RequiresAuthentication => "requires_authentication",
            Self::RequiresServiceSession => "requires_service_session",
            Self::RequiresIndependentLogin => "requires_independent_login",
            Self::RequiresSecondFactor => "requires_second_factor",
            Self::Degraded => "degraded",
            Self::Unavailable => "unavailable",
            Self::NotConfigured => "not_configured",
        }
    }

    /// Whether the UI may offer the service as usable right now.
    pub const fn is_usable(self) -> bool {
        matches!(self, Self::Available | Self::Degraded)
    }

    /// Translation key for the status label.  Error details remain owned by
    /// the Rust service adapter and are never represented here.
    pub const fn display_name_key(self) -> &'static str {
        match self {
            Self::Unknown => "service_availability.unknown",
            Self::Available => "service_availability.available",
            Self::RequiresAuthentication => "service_availability.requires_authentication",
            Self::RequiresServiceSession => "service_availability.requires_service_session",
            Self::RequiresIndependentLogin => "service_availability.requires_independent_login",
            Self::RequiresSecondFactor => "service_availability.requires_second_factor",
            Self::Degraded => "service_availability.degraded",
            Self::Unavailable => "service_availability.unavailable",
            Self::NotConfigured => "service_availability.not_configured",
        }
    }
}

/// Describes which credential boundary a service uses.  This is safe
/// presentation metadata; it never contains a credential or a session value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServiceAuthenticationSource {
    None,
    IdentitySession,
    ServiceSession,
    IndependentLogin,
    /// Local portal or operating-system network state, not an Auth session.
    LocalNetworkContext,
    AdapterUnavailable,
}

impl ServiceAuthenticationSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::IdentitySession => "identity_session",
            Self::ServiceSession => "service_session",
            Self::IndependentLogin => "independent_login",
            Self::LocalNetworkContext => "local_network_context",
            Self::AdapterUnavailable => "adapter_unavailable",
        }
    }
}

/// Whether a capability only reads data, changes state, or performs an
/// account/network action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityAccess {
    Read,
    Write,
    Action,
}

impl CapabilityAccess {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Action => "action",
        }
    }
}

/// Authentication boundary for a capability.  These are policy labels, never
/// the credentials or tokens that satisfy them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthenticationRequirement {
    Anonymous,
    IdentitySession,
    ServiceSession,
    IdentityAndServiceSession,
    /// A local network context or process-local connection target is needed.
    LocalNetworkContext,
}

impl AuthenticationRequirement {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anonymous => "anonymous",
            Self::IdentitySession => "identity_session",
            Self::ServiceSession => "service_session",
            Self::IdentityAndServiceSession => "identity_and_service_session",
            Self::LocalNetworkContext => "local_network_context",
        }
    }
}

/// A stable operation that a service can advertise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub enum ServiceCapability {
    Authenticate,
    Refresh,
    ReadCourses,
    ReadTermCalendar,
    ReadSchoolCalendar,
    ReadSchedule,
    ReadAssignments,
    ReadAnnouncements,
    ReadClassroomAvailability,
    ReadElectricityRemainder,
    ReadElectricityHistory,
    ReadGrades,
    ReadExams,
    BrowsePortal,
    ReadNetworkAccount,
    ReadNetworkBalance,
    ManageTrustedDevices,
    ManageOnlineDevices,
    ReadNetworkStatus,
    ConnectNetwork,
    DisconnectNetwork,
    SearchLibrary,
    ReadLibraryAreas,
    ReadLibraryAccount,
    ReadLibraryLoans,
    ReadLibraryFines,
    ReadLibrarySeats,
    ReadLibrarySocketStatus,
    ReadCardBalance,
    ReadCardTransactions,
}

/// Static metadata for one capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceCapabilityMetadata {
    pub key: &'static str,
    pub display_name_key: &'static str,
    pub access: CapabilityAccess,
    pub authentication: AuthenticationRequirement,
}

/// The proof boundary and product route for one service-owned capability.
///
/// This is deliberately kept out of the Flutter DTO: the bridge only needs
/// the stable capability key and its safe presentation metadata.  Rust uses
/// this contract to decide which keys may cross the bridge after a concrete
/// response proof.  The route names are application action keys, never URLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceCapabilityContract {
    pub proof: &'static str,
    pub route: &'static str,
}

impl ServiceCapability {
    /// Stable machine-readable capability key.
    pub const fn as_str(self) -> &'static str {
        self.metadata().key
    }

    pub const fn metadata(self) -> ServiceCapabilityMetadata {
        use AuthenticationRequirement::{Anonymous, IdentityAndServiceSession, ServiceSession};
        use CapabilityAccess::{Action, Read, Write};

        let (key, access, authentication) = match self {
            Self::Authenticate => ("authenticate", Action, Anonymous),
            Self::Refresh => ("refresh", Action, ServiceSession),
            Self::ReadCourses => ("read_courses", Read, IdentityAndServiceSession),
            Self::ReadTermCalendar => ("read_term_calendar", Read, IdentityAndServiceSession),
            Self::ReadSchoolCalendar => ("read_school_calendar", Read, IdentityAndServiceSession),
            Self::ReadSchedule => ("read_schedule", Read, IdentityAndServiceSession),
            Self::ReadAssignments => ("read_assignments", Read, IdentityAndServiceSession),
            Self::ReadAnnouncements => ("read_announcements", Read, IdentityAndServiceSession),
            Self::ReadClassroomAvailability => (
                "read_classroom_availability",
                Read,
                IdentityAndServiceSession,
            ),
            Self::ReadElectricityRemainder => (
                "read_electricity_remainder",
                Read,
                IdentityAndServiceSession,
            ),
            Self::ReadElectricityHistory => {
                ("read_electricity_history", Read, IdentityAndServiceSession)
            }
            Self::ReadGrades => ("read_grades", Read, IdentityAndServiceSession),
            Self::ReadExams => ("read_exams", Read, IdentityAndServiceSession),
            Self::BrowsePortal => ("browse_portal", Read, IdentityAndServiceSession),
            Self::ReadNetworkAccount => ("read_network_account", Read, ServiceSession),
            Self::ReadNetworkBalance => ("read_network_balance", Read, ServiceSession),
            Self::ManageTrustedDevices => ("manage_trusted_devices", Write, ServiceSession),
            Self::ManageOnlineDevices => ("manage_online_devices", Write, ServiceSession),
            Self::ReadNetworkStatus => ("read_network_status", Read, Anonymous),
            Self::ConnectNetwork => ("connect_network", Action, Anonymous),
            Self::DisconnectNetwork => ("disconnect_network", Action, ServiceSession),
            Self::SearchLibrary => ("search_library", Read, IdentityAndServiceSession),
            Self::ReadLibraryAreas => ("read_library_areas", Read, IdentityAndServiceSession),
            Self::ReadLibraryAccount => ("read_library_account", Read, IdentityAndServiceSession),
            Self::ReadLibraryLoans => ("read_library_loans", Read, IdentityAndServiceSession),
            Self::ReadLibraryFines => ("read_library_fines", Read, IdentityAndServiceSession),
            Self::ReadLibrarySeats => ("read_library_seats", Read, IdentityAndServiceSession),
            Self::ReadLibrarySocketStatus => (
                "read_library_socket_status",
                Read,
                IdentityAndServiceSession,
            ),
            Self::ReadCardBalance => ("read_card_balance", Read, IdentityAndServiceSession),
            Self::ReadCardTransactions => {
                ("read_card_transactions", Read, IdentityAndServiceSession)
            }
        };

        ServiceCapabilityMetadata {
            key,
            display_name_key: match self {
                Self::Authenticate => "service_capability.authenticate",
                Self::Refresh => "service_capability.refresh",
                Self::ReadCourses => "service_capability.read_courses",
                Self::ReadTermCalendar => "service_capability.read_term_calendar",
                Self::ReadSchoolCalendar => "service_capability.read_school_calendar",
                Self::ReadSchedule => "service_capability.read_schedule",
                Self::ReadAssignments => "service_capability.read_assignments",
                Self::ReadAnnouncements => "service_capability.read_announcements",
                Self::ReadClassroomAvailability => "service_capability.read_classroom_availability",
                Self::ReadElectricityRemainder => "service_capability.read_electricity_remainder",
                Self::ReadElectricityHistory => "service_capability.read_electricity_history",
                Self::ReadGrades => "service_capability.read_grades",
                Self::ReadExams => "service_capability.read_exams",
                Self::BrowsePortal => "service_capability.browse_portal",
                Self::ReadNetworkAccount => "service_capability.read_network_account",
                Self::ReadNetworkBalance => "service_capability.read_network_balance",
                Self::ManageTrustedDevices => "service_capability.manage_trusted_devices",
                Self::ManageOnlineDevices => "service_capability.manage_online_devices",
                Self::ReadNetworkStatus => "service_capability.read_network_status",
                Self::ConnectNetwork => "service_capability.connect_network",
                Self::DisconnectNetwork => "service_capability.disconnect_network",
                Self::SearchLibrary => "service_capability.search_library",
                Self::ReadLibraryAreas => "service_capability.read_library_areas",
                Self::ReadLibraryAccount => "service_capability.read_library_account",
                Self::ReadLibraryLoans => "service_capability.read_library_loans",
                Self::ReadLibraryFines => "service_capability.read_library_fines",
                Self::ReadLibrarySeats => "service_capability.read_library_seats",
                Self::ReadLibrarySocketStatus => "service_capability.read_library_socket_status",
                Self::ReadCardBalance => "service_capability.read_card_balance",
                Self::ReadCardTransactions => "service_capability.read_card_transactions",
            },
            access,
            authentication,
        }
    }

    /// Returns the service-specific proof and product route for this
    /// capability.  A capability that is meaningful for another service is
    /// intentionally represented by `None`; this prevents a broad enum value
    /// from becoming an accidental cross-service advertisement.
    pub const fn contract_for(
        self,
        service: CatalogServiceId,
    ) -> Option<ServiceCapabilityContract> {
        use CatalogServiceId::{
            CampusCard, Classroom, Electricity, Identity, Info, Learn, Library, Registrar, Tunet,
            Usereg,
        };

        let (proof, route) = match (service, self) {
            (Identity, Self::Authenticate) => ("identity_authentication", "authenticate"),
            (Learn, Self::Refresh) => ("learn_service_session", "refresh"),
            (Learn, Self::ReadCourses) => ("learn_service_session", "overview"),
            (Learn, Self::ReadTermCalendar) => ("learn_service_session", "learn_calendar"),
            (Learn, Self::ReadSchoolCalendar) => ("learn_service_session", "school_calendar"),
            (Learn, Self::ReadSchedule) => ("overview_resolver", "overview"),
            (Learn, Self::ReadAssignments) => ("learn_todos_session", "overview"),
            (Learn, Self::ReadAnnouncements) => ("learn_service_session", "learn_announcements"),
            (Registrar, Self::Refresh) => ("registrar_service_session", "refresh"),
            (Registrar, Self::ReadGrades) => ("registrar_grades_session", "grades"),
            (Registrar, Self::ReadExams) => ("registrar_exam_session", "exams"),
            (Info, Self::Refresh) => ("info_service_session", "refresh"),
            (Info, Self::ReadAnnouncements) => ("info_service_session", "info_news"),
            (Classroom, Self::Refresh) => ("classroom_service_session", "refresh"),
            (Classroom, Self::ReadClassroomAvailability) => {
                ("classroom_service_session", "classroom")
            }
            (Electricity, Self::Refresh) => ("electricity_service_session", "refresh"),
            (Electricity, Self::ReadElectricityRemainder) => {
                ("electricity_service_session", "electricity_remainder")
            }
            (Electricity, Self::ReadElectricityHistory) => {
                ("electricity_service_session", "electricity_history")
            }
            (Usereg, Self::Refresh) => ("usereg_service_session", "refresh"),
            (Usereg, Self::ReadNetworkAccount) => ("usereg_service_session", "usereg_account"),
            (Usereg, Self::ReadNetworkBalance) => ("usereg_service_session", "usereg_balance"),
            (Usereg, Self::ManageTrustedDevices) => ("usereg_service_session", "usereg_devices"),
            (Usereg, Self::ManageOnlineDevices) => ("usereg_service_session", "usereg_devices"),
            (Tunet, Self::Refresh) => ("tunet_local_status", "refresh"),
            (Tunet, Self::ReadNetworkStatus) => ("tunet_local_status", "tunet_status"),
            (Tunet, Self::ConnectNetwork) => ("tunet_connect_action", "tunet_connect"),
            (Tunet, Self::DisconnectNetwork) => ("tunet_connection_target", "tunet_disconnect"),
            (Library, Self::Refresh) => ("library_service_session", "refresh"),
            (Library, Self::SearchLibrary) => ("library_service_session", "library_search"),
            (Library, Self::ReadLibraryAreas) => ("library_service_session", "library_areas"),
            (Library, Self::ReadLibraryAccount) => ("library_service_session", "library_account"),
            (Library, Self::ReadLibraryLoans) => ("library_service_session", "library_loans"),
            (Library, Self::ReadLibraryFines) => ("library_service_session", "library_fines"),
            (Library, Self::ReadLibrarySeats) => ("library_service_session", "library_seats"),
            (Library, Self::ReadLibrarySocketStatus) => {
                ("library_service_session", "library_socket_status")
            }
            (CampusCard, Self::Refresh) => ("campus_card_service_session", "refresh"),
            (CampusCard, Self::ReadCardBalance) => ("campus_card_service_session", "card_balance"),
            (CampusCard, Self::ReadCardTransactions) => {
                ("campus_card_service_session", "card_transactions")
            }
            _ => return None,
        };

        Some(ServiceCapabilityContract { proof, route })
    }

    /// Returns capability metadata in the context of its owning service.
    ///
    /// `Refresh` is shared by services with different authentication
    /// boundaries. Learning/INFO/library/card refresh requires both the
    /// unified identity session and the target service proof. TUNet observes
    /// local network state, while USEREG uses its separate Auth account.
    /// Keeping the capability key stable while resolving this policy at the
    /// service boundary prevents the bridge from displaying a weaker
    /// authentication requirement than the runtime actually enforces.
    pub const fn metadata_for(self, service: CatalogServiceId) -> ServiceCapabilityMetadata {
        let metadata = self.metadata();
        let authentication = match (self, service) {
            (Self::Refresh, CatalogServiceId::Tunet)
            | (Self::DisconnectNetwork, CatalogServiceId::Tunet) => {
                AuthenticationRequirement::LocalNetworkContext
            }
            (Self::ReadNetworkStatus | Self::ConnectNetwork, CatalogServiceId::Tunet) => {
                AuthenticationRequirement::Anonymous
            }
            (
                Self::Refresh,
                CatalogServiceId::Learn
                | CatalogServiceId::Registrar
                | CatalogServiceId::Info
                | CatalogServiceId::Classroom
                | CatalogServiceId::Electricity
                | CatalogServiceId::Library
                | CatalogServiceId::CampusCard,
            ) => AuthenticationRequirement::IdentityAndServiceSession,
            _ => metadata.authentication,
        };

        ServiceCapabilityMetadata {
            authentication,
            ..metadata
        }
    }
}

/// A stable, ordered capability set attached to a service definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceCapabilities {
    pub items: &'static [ServiceCapability],
}

impl ServiceCapabilities {
    pub const fn new(items: &'static [ServiceCapability]) -> Self {
        Self { items }
    }

    pub fn contains(&self, capability: ServiceCapability) -> bool {
        self.items.contains(&capability)
    }

    /// Returns capability metadata without an owning service context. Use
    /// [`ServiceDefinition::capability_metadata`] for catalog definitions so
    /// shared capabilities such as `refresh` receive their real
    /// authentication boundary.
    pub fn metadata(&self) -> impl Iterator<Item = ServiceCapabilityMetadata> + '_ {
        self.items.iter().copied().map(ServiceCapability::metadata)
    }
}

/// Immutable definition of a service's identity and advertised behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceDefinition {
    pub id: CatalogServiceId,
    pub category: ServiceCategory,
    pub presentation: ServicePresentation,
    pub capabilities: ServiceCapabilities,
    pub default_availability: ServiceAvailability,
    pub authentication_source: ServiceAuthenticationSource,
    pub visible_by_default: bool,
}

impl ServiceDefinition {
    /// Returns capability metadata with the authentication boundary resolved
    /// for this service.  A capability such as `refresh` is shared by several
    /// services, but its real prerequisite differs between a shared identity
    /// handoff and an independent network login; callers displaying a
    /// definition must use this contextual view rather than the generic
    /// capability metadata.
    pub fn capability_metadata(self) -> impl Iterator<Item = ServiceCapabilityMetadata> {
        self.capabilities
            .items
            .iter()
            .copied()
            .map(move |capability| capability.metadata_for(self.id))
    }
}

/// A definition paired with the latest coarse runtime status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceCatalogEntry {
    pub definition: ServiceDefinition,
    pub availability: ServiceAvailability,
}

impl ServiceCatalogEntry {
    pub const fn id(self) -> CatalogServiceId {
        self.definition.id
    }

    pub const fn category(self) -> ServiceCategory {
        self.definition.category
    }

    pub const fn presentation(self) -> ServicePresentation {
        self.definition.presentation
    }

    pub const fn capabilities(self) -> ServiceCapabilities {
        self.definition.capabilities
    }

    pub const fn authentication_source(self) -> ServiceAuthenticationSource {
        self.definition.authentication_source
    }

    pub const fn is_visible(self) -> bool {
        self.definition.visible_by_default
    }
}

/// In-memory catalog state.  It contains only safe metadata and coarse
/// availability values; service adapters retain all transport/session state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceCatalog {
    entries: Vec<ServiceCatalogEntry>,
}

impl Default for ServiceCatalog {
    fn default() -> Self {
        Self::standard()
    }
}

impl ServiceCatalog {
    /// Builds the standard THYou catalog in stable order.
    pub fn standard() -> Self {
        Self {
            entries: STANDARD_SERVICE_DEFINITIONS
                .iter()
                .copied()
                .map(|definition| ServiceCatalogEntry {
                    definition,
                    availability: definition.default_availability,
                })
                .collect(),
        }
    }

    pub fn entries(&self) -> &[ServiceCatalogEntry] {
        &self.entries
    }

    pub fn find(&self, id: CatalogServiceId) -> Option<&ServiceCatalogEntry> {
        self.entries.iter().find(|entry| entry.id() == id)
    }

    pub fn visible_entries(&self) -> impl Iterator<Item = &ServiceCatalogEntry> {
        self.entries.iter().filter(|entry| entry.is_visible())
    }

    pub fn entries_in_category(
        &self,
        category: ServiceCategory,
    ) -> impl Iterator<Item = &ServiceCatalogEntry> {
        self.entries
            .iter()
            .filter(move |entry| entry.category() == category)
    }

    /// Updates only the safe status field for a known service.
    pub fn set_availability(&mut self, id: CatalogServiceId, availability: ServiceAvailability) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id() == id) {
            entry.availability = availability;
        }
    }
}

const IDENTITY_CAPABILITIES: &[ServiceCapability] = &[ServiceCapability::Authenticate];
const LEARN_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadCourses,
    ServiceCapability::ReadTermCalendar,
    ServiceCapability::ReadSchoolCalendar,
    ServiceCapability::ReadSchedule,
    ServiceCapability::ReadAnnouncements,
];
const REGISTRAR_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadGrades,
    ServiceCapability::ReadExams,
];
const INFO_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadAnnouncements,
];
const CLASSROOM_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadClassroomAvailability,
];
const ELECTRICITY_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadElectricityRemainder,
    ServiceCapability::ReadElectricityHistory,
];
const USEREG_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadNetworkAccount,
    ServiceCapability::ReadNetworkBalance,
    ServiceCapability::ManageOnlineDevices,
];
const TUNET_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadNetworkStatus,
    ServiceCapability::ConnectNetwork,
    ServiceCapability::DisconnectNetwork,
];
const LIBRARY_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadLibraryAreas,
    ServiceCapability::ReadLibrarySeats,
    ServiceCapability::ReadLibrarySocketStatus,
];
const CAMPUS_CARD_CAPABILITIES: &[ServiceCapability] = &[
    ServiceCapability::Refresh,
    ServiceCapability::ReadCardBalance,
    ServiceCapability::ReadCardTransactions,
];

/// The canonical service definitions.  All strings here are safe presentation
/// or metadata keys; they are never endpoint names or authentication material.
pub const STANDARD_SERVICE_DEFINITIONS: &[ServiceDefinition] = &[
    ServiceDefinition {
        id: CatalogServiceId::Identity,
        category: ServiceCategory::Identity,
        presentation: ServicePresentation {
            display_name: "统一认证",
            display_name_key: "service.identity.name",
            icon_key: "shield_person",
        },
        capabilities: ServiceCapabilities::new(IDENTITY_CAPABILITIES),
        default_availability: ServiceAvailability::Unknown,
        authentication_source: ServiceAuthenticationSource::None,
        visible_by_default: false,
    },
    ServiceDefinition {
        id: CatalogServiceId::Learn,
        category: ServiceCategory::Learning,
        presentation: ServicePresentation {
            display_name: "网络学堂",
            display_name_key: "service.learn.name",
            icon_key: "menu_book",
        },
        capabilities: ServiceCapabilities::new(LEARN_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresAuthentication,
        authentication_source: ServiceAuthenticationSource::IdentitySession,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::Registrar,
        category: ServiceCategory::Academic,
        presentation: ServicePresentation {
            display_name: "教务系统",
            display_name_key: "service.registrar.name",
            icon_key: "school",
        },
        capabilities: ServiceCapabilities::new(REGISTRAR_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresAuthentication,
        authentication_source: ServiceAuthenticationSource::IdentitySession,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::Info,
        category: ServiceCategory::Information,
        presentation: ServicePresentation {
            display_name: "信息门户",
            display_name_key: "service.info.name",
            icon_key: "article",
        },
        capabilities: ServiceCapabilities::new(INFO_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresServiceSession,
        authentication_source: ServiceAuthenticationSource::ServiceSession,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::Classroom,
        category: ServiceCategory::Academic,
        presentation: ServicePresentation {
            display_name: "教室查询",
            display_name_key: "service.classroom.name",
            icon_key: "meeting_room",
        },
        capabilities: ServiceCapabilities::new(CLASSROOM_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresServiceSession,
        authentication_source: ServiceAuthenticationSource::ServiceSession,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::Electricity,
        category: ServiceCategory::Campus,
        presentation: ServicePresentation {
            display_name: "宿舍电费",
            display_name_key: "service.electricity.name",
            icon_key: "electric_bolt",
        },
        capabilities: ServiceCapabilities::new(ELECTRICITY_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresServiceSession,
        authentication_source: ServiceAuthenticationSource::ServiceSession,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::Usereg,
        category: ServiceCategory::Network,
        presentation: ServicePresentation {
            display_name: "网络自助",
            display_name_key: "service.usereg.name",
            icon_key: "manage_accounts",
        },
        capabilities: ServiceCapabilities::new(USEREG_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresIndependentLogin,
        authentication_source: ServiceAuthenticationSource::IndependentLogin,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::Tunet,
        category: ServiceCategory::Network,
        presentation: ServicePresentation {
            display_name: "校园网",
            display_name_key: "service.tunet.name",
            icon_key: "wifi",
        },
        capabilities: ServiceCapabilities::new(TUNET_CAPABILITIES),
        default_availability: ServiceAvailability::Available,
        authentication_source: ServiceAuthenticationSource::LocalNetworkContext,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::Library,
        category: ServiceCategory::Library,
        presentation: ServicePresentation {
            display_name: "图书馆",
            display_name_key: "service.library.name",
            icon_key: "local_library",
        },
        capabilities: ServiceCapabilities::new(LIBRARY_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresServiceSession,
        authentication_source: ServiceAuthenticationSource::ServiceSession,
        visible_by_default: true,
    },
    ServiceDefinition {
        id: CatalogServiceId::CampusCard,
        category: ServiceCategory::CampusCard,
        presentation: ServicePresentation {
            display_name: "校园卡",
            display_name_key: "service.campus_card.name",
            icon_key: "credit_card",
        },
        capabilities: ServiceCapabilities::new(CAMPUS_CARD_CAPABILITIES),
        default_availability: ServiceAvailability::RequiresServiceSession,
        authentication_source: ServiceAuthenticationSource::ServiceSession,
        visible_by_default: true,
    },
];


/// High-risk or payment-bearing campus flows that are intentionally kept
/// WebView-only (never executed as direct writes or bearer-token payment APIs
/// in the Rust engine).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CampusWebViewFlow {
    ElectricityRecharge,
    CampusCardQrTopUp,
    SportsOnlinePayment,
    HospitalRegistration,
    HospitalReimbursement,
    LogisticsRepair,
    LogisticsDining,
    LogisticsHotelBooking,
    TuitionAndDormPayment,
    AccountPasswordChange,
    ElectronicFeeHall,
    TuitionInvoicePortal,
    VisitorTemporaryReport,
    VisitorRelativesReport,
    HukouService,
    CampusComplaintPortal,
    LearningConsultBooking,
    LearningWorkshopBooking,
    TeachingBuildingStudyRoom,
    HealthCheckupReport,
    CampusRegulationsSearch,
    PersonalDataArchive,
    ItsUserService,
    ArchiveDestinationQuery,
    CareerProcedures,
    DegreeApplication,
    InfoAiAssistant,
    ServiceHallOfflineMap,
    GraduateCourseSelection,
    GraduateStatusChange,
    ScholarshipAidApply,
    FinanceReimbursement,
    FinanceTravelPlatform,
    FinanceApprovalSystem,
    ProcurementPlatform,
    ResearchManagementSystem,
    TechTransferSystem,
    LabSafetySystem,
    EquipmentSharingPlatform,
    CampusFacilityBooking,
    ForeignAffairsSystem,
    DeepseekCampusService,
    CampusComputePlatform,
    StudentActivityApply,
    SecondTranscriptPortal,
    ElectronicBillDownload,
    ThuGitHosting,
    ThuOverleafLatex,
    AudioTranscriptionAssistant,
    TunaMirrors,
    ItFaultRepair,
    EduroamGuest,
    TranscriptPrintApply,
    EnrollmentCertPrintApply,
    DeferredExamApply,
    LibraryStudyRoomBooking,
    LibraryBorrowingPermission,
    StudentHonorAwardApply,
    StudentSocialPractice,
    IdeologicalPracticePlatform,
    OverseasShortTermStudy,
    DormHousingApply,
    GraduateOffCampusSubsidy,
    CampusCardAccessAuth,
    InfoMeetingRoomBooking,
    MabeiSportsCompetition,
    HistoryMuseumBooking,
    CampusGroupVisitBooking,
    ThuIptv,
    FinanceComprehensivePortal,
    LabReagentManagement,
    StateAssetsManagement,
    PartyMemberManagement,
    ThuSurveyPlatform,
    PresidentMailbox,
    BanshiServiceSearch,
    PersonalInfoMaintenance,
    AuthwebFullLoginLog,
}

/// Complete ordered list of canonical WebView-only campus flows.
pub const ALL_CAMPUS_WEBVIEW_FLOWS: &[CampusWebViewFlow] = &[
    CampusWebViewFlow::ElectricityRecharge,
    CampusWebViewFlow::CampusCardQrTopUp,
    CampusWebViewFlow::SportsOnlinePayment,
    CampusWebViewFlow::HospitalRegistration,
    CampusWebViewFlow::HospitalReimbursement,
    CampusWebViewFlow::LogisticsRepair,
    CampusWebViewFlow::LogisticsDining,
    CampusWebViewFlow::LogisticsHotelBooking,
    CampusWebViewFlow::TuitionAndDormPayment,
    CampusWebViewFlow::AccountPasswordChange,
    CampusWebViewFlow::ElectronicFeeHall,
    CampusWebViewFlow::TuitionInvoicePortal,
    CampusWebViewFlow::VisitorTemporaryReport,
    CampusWebViewFlow::VisitorRelativesReport,
    CampusWebViewFlow::HukouService,
    CampusWebViewFlow::CampusComplaintPortal,
    CampusWebViewFlow::LearningConsultBooking,
    CampusWebViewFlow::LearningWorkshopBooking,
    CampusWebViewFlow::TeachingBuildingStudyRoom,
    CampusWebViewFlow::HealthCheckupReport,
    CampusWebViewFlow::CampusRegulationsSearch,
    CampusWebViewFlow::PersonalDataArchive,
    CampusWebViewFlow::ItsUserService,
    CampusWebViewFlow::ArchiveDestinationQuery,
    CampusWebViewFlow::CareerProcedures,
    CampusWebViewFlow::DegreeApplication,
    CampusWebViewFlow::InfoAiAssistant,
    CampusWebViewFlow::ServiceHallOfflineMap,
    CampusWebViewFlow::GraduateCourseSelection,
    CampusWebViewFlow::GraduateStatusChange,
    CampusWebViewFlow::ScholarshipAidApply,
    CampusWebViewFlow::FinanceReimbursement,
    CampusWebViewFlow::FinanceTravelPlatform,
    CampusWebViewFlow::FinanceApprovalSystem,
    CampusWebViewFlow::ProcurementPlatform,
    CampusWebViewFlow::ResearchManagementSystem,
    CampusWebViewFlow::TechTransferSystem,
    CampusWebViewFlow::LabSafetySystem,
    CampusWebViewFlow::EquipmentSharingPlatform,
    CampusWebViewFlow::CampusFacilityBooking,
    CampusWebViewFlow::ForeignAffairsSystem,
    CampusWebViewFlow::DeepseekCampusService,
    CampusWebViewFlow::CampusComputePlatform,
    CampusWebViewFlow::StudentActivityApply,
    CampusWebViewFlow::SecondTranscriptPortal,
    CampusWebViewFlow::ElectronicBillDownload,
    CampusWebViewFlow::ThuGitHosting,
    CampusWebViewFlow::ThuOverleafLatex,
    CampusWebViewFlow::AudioTranscriptionAssistant,
    CampusWebViewFlow::TunaMirrors,
    CampusWebViewFlow::ItFaultRepair,
    CampusWebViewFlow::EduroamGuest,
    CampusWebViewFlow::TranscriptPrintApply,
    CampusWebViewFlow::EnrollmentCertPrintApply,
    CampusWebViewFlow::DeferredExamApply,
    CampusWebViewFlow::LibraryStudyRoomBooking,
    CampusWebViewFlow::LibraryBorrowingPermission,
    CampusWebViewFlow::StudentHonorAwardApply,
    CampusWebViewFlow::StudentSocialPractice,
    CampusWebViewFlow::IdeologicalPracticePlatform,
    CampusWebViewFlow::OverseasShortTermStudy,
    CampusWebViewFlow::DormHousingApply,
    CampusWebViewFlow::GraduateOffCampusSubsidy,
    CampusWebViewFlow::CampusCardAccessAuth,
    CampusWebViewFlow::InfoMeetingRoomBooking,
    CampusWebViewFlow::MabeiSportsCompetition,
    CampusWebViewFlow::HistoryMuseumBooking,
    CampusWebViewFlow::CampusGroupVisitBooking,
    CampusWebViewFlow::ThuIptv,
    CampusWebViewFlow::FinanceComprehensivePortal,
    CampusWebViewFlow::LabReagentManagement,
    CampusWebViewFlow::StateAssetsManagement,
    CampusWebViewFlow::PartyMemberManagement,
    CampusWebViewFlow::ThuSurveyPlatform,
    CampusWebViewFlow::PresidentMailbox,
    CampusWebViewFlow::BanshiServiceSearch,
    CampusWebViewFlow::PersonalInfoMaintenance,
    CampusWebViewFlow::AuthwebFullLoginLog,
];

impl CampusWebViewFlow {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ElectricityRecharge => "electricity_recharge",
            Self::CampusCardQrTopUp => "campus_card_qr_topup",
            Self::SportsOnlinePayment => "sports_online_payment",
            Self::HospitalRegistration => "hospital_registration",
            Self::HospitalReimbursement => "hospital_reimbursement",
            Self::LogisticsRepair => "logistics_93001_repair",
            Self::LogisticsDining => "logistics_93001_dining",
            Self::LogisticsHotelBooking => "logistics_93001_hotel_booking",
            Self::TuitionAndDormPayment => "tuition_and_dorm_payment",
            Self::AccountPasswordChange => "account_password_change",
            Self::ElectronicFeeHall => "electronic_fee_hall",
            Self::TuitionInvoicePortal => "tuition_invoice_portal",
            Self::VisitorTemporaryReport => "visitor_temporary_report",
            Self::VisitorRelativesReport => "visitor_relatives_report",
            Self::HukouService => "hukou_service",
            Self::CampusComplaintPortal => "campus_complaint_portal",
            Self::LearningConsultBooking => "learning_consult_booking",
            Self::LearningWorkshopBooking => "learning_workshop_booking",
            Self::TeachingBuildingStudyRoom => "teaching_building_study_room",
            Self::HealthCheckupReport => "health_checkup_report",
            Self::CampusRegulationsSearch => "campus_regulations_search",
            Self::PersonalDataArchive => "personal_data_archive",
            Self::ItsUserService => "its_user_service",
            Self::ArchiveDestinationQuery => "archive_destination_query",
            Self::CareerProcedures => "career_procedures",
            Self::DegreeApplication => "degree_application",
            Self::InfoAiAssistant => "info_ai_assistant",
            Self::ServiceHallOfflineMap => "service_hall_offline_map",
            Self::GraduateCourseSelection => "graduate_course_selection",
            Self::GraduateStatusChange => "graduate_status_change",
            Self::ScholarshipAidApply => "scholarship_aid_apply",
            Self::FinanceReimbursement => "finance_reimbursement",
            Self::FinanceTravelPlatform => "finance_travel_platform",
            Self::FinanceApprovalSystem => "finance_approval_system",
            Self::ProcurementPlatform => "procurement_platform",
            Self::ResearchManagementSystem => "research_management_system",
            Self::TechTransferSystem => "tech_transfer_system",
            Self::LabSafetySystem => "lab_safety_system",
            Self::EquipmentSharingPlatform => "equipment_sharing_platform",
            Self::CampusFacilityBooking => "campus_facility_booking",
            Self::ForeignAffairsSystem => "foreign_affairs_system",
            Self::DeepseekCampusService => "deepseek_campus_service",
            Self::CampusComputePlatform => "campus_compute_platform",
            Self::StudentActivityApply => "student_activity_apply",
            Self::SecondTranscriptPortal => "second_transcript_portal",
            Self::ElectronicBillDownload => "electronic_bill_download",
            Self::ThuGitHosting => "thu_git_hosting",
            Self::ThuOverleafLatex => "thu_overleaf_latex",
            Self::AudioTranscriptionAssistant => "audio_transcription_assistant",
            Self::TunaMirrors => "tuna_mirrors",
            Self::ItFaultRepair => "it_fault_repair",
            Self::EduroamGuest => "eduroam_guest",
            Self::TranscriptPrintApply => "transcript_print_apply",
            Self::EnrollmentCertPrintApply => "enrollment_cert_print_apply",
            Self::DeferredExamApply => "deferred_exam_apply",
            Self::LibraryStudyRoomBooking => "library_study_room_booking",
            Self::LibraryBorrowingPermission => "library_borrowing_permission",
            Self::StudentHonorAwardApply => "student_honor_award_apply",
            Self::StudentSocialPractice => "student_social_practice",
            Self::IdeologicalPracticePlatform => "ideological_practice_platform",
            Self::OverseasShortTermStudy => "overseas_short_term_study",
            Self::DormHousingApply => "dorm_housing_apply",
            Self::GraduateOffCampusSubsidy => "graduate_off_campus_subsidy",
            Self::CampusCardAccessAuth => "campus_card_access_auth",
            Self::InfoMeetingRoomBooking => "info_meeting_room_booking",
            Self::MabeiSportsCompetition => "mabei_sports_competition",
            Self::HistoryMuseumBooking => "history_museum_booking",
            Self::CampusGroupVisitBooking => "campus_group_visit_booking",
            Self::ThuIptv => "thu_iptv",
            Self::FinanceComprehensivePortal => "finance_comprehensive_portal",
            Self::LabReagentManagement => "lab_reagent_management",
            Self::StateAssetsManagement => "state_assets_management",
            Self::PartyMemberManagement => "party_member_management",
            Self::ThuSurveyPlatform => "thu_survey_platform",
            Self::PresidentMailbox => "president_mailbox",
            Self::BanshiServiceSearch => "banshi_service_search",
            Self::PersonalInfoMaintenance => "personal_info_maintenance",
            Self::AuthwebFullLoginLog => "authweb_full_login_log",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        ALL_CAMPUS_WEBVIEW_FLOWS
            .iter()
            .copied()
            .find(|flow| flow.as_str() == key)
    }

    pub const fn entry(self) -> &'static CampusWebViewEntry {
        canonical_webview_entry(self)
    }

    pub const fn url(self) -> &'static str {
        self.entry().url
    }
}

/// Canonical WebView-only entry metadata for a high-risk campus flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CampusWebViewEntry {
    pub flow: CampusWebViewFlow,
    pub key: &'static str,
    pub display_name: &'static str,
    pub display_name_key: &'static str,
    pub category: ServiceCategory,
    pub url: &'static str,
}

/// Canonical WebView-only entry URLs for all high-risk campus flows.
pub const CANONICAL_WEBVIEW_ENTRIES: &[CampusWebViewEntry] = &[
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ElectricityRecharge,
        key: CampusWebViewFlow::ElectricityRecharge.as_str(),
        display_name: "宿舍电费充值",
        display_name_key: "webview.electricity.recharge",
        category: ServiceCategory::Campus,
        url: crate::dorm_electricity_read::ELECTRICITY_RECHARGE_WEBVIEW_URL,
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CampusCardQrTopUp,
        key: CampusWebViewFlow::CampusCardQrTopUp.as_str(),
        display_name: "校园卡扫码充值",
        display_name_key: "webview.campus_card.qr_topup",
        category: ServiceCategory::CampusCard,
        url: crate::campus_card_write::CARD_QR_TOPUP_WEBVIEW_URL,
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::SportsOnlinePayment,
        key: CampusWebViewFlow::SportsOnlinePayment.as_str(),
        display_name: "体育场馆在线支付",
        display_name_key: "webview.sports.online_payment",
        category: ServiceCategory::Campus,
        url: "https://50.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::HospitalRegistration,
        key: CampusWebViewFlow::HospitalRegistration.as_str(),
        display_name: "校医院挂号",
        display_name_key: "webview.hospital.registration",
        category: ServiceCategory::Campus,
        url: "https://hospital.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::HospitalReimbursement,
        key: CampusWebViewFlow::HospitalReimbursement.as_str(),
        display_name: "校医院公费医疗报销",
        display_name_key: "webview.hospital.reimbursement",
        category: ServiceCategory::Campus,
        url: "https://hospital.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LogisticsRepair,
        key: CampusWebViewFlow::LogisticsRepair.as_str(),
        display_name: "后勤93001报修",
        display_name_key: "webview.logistics_93001.repair",
        category: ServiceCategory::Campus,
        url: "https://93001.tsinghua.edu.cn/#/repair",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LogisticsDining,
        key: CampusWebViewFlow::LogisticsDining.as_str(),
        display_name: "后勤93001餐饮服务",
        display_name_key: "webview.logistics_93001.dining",
        category: ServiceCategory::Campus,
        url: "https://93001.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LogisticsHotelBooking,
        key: CampusWebViewFlow::LogisticsHotelBooking.as_str(),
        display_name: "后勤93001接待住宿预订",
        display_name_key: "webview.logistics_93001.hotel_booking",
        category: ServiceCategory::Campus,
        url: "https://93001.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::TuitionAndDormPayment,
        key: CampusWebViewFlow::TuitionAndDormPayment.as_str(),
        display_name: "学费与住宿费缴纳",
        display_name_key: "webview.finance.tuition_and_dorm_payment",
        category: ServiceCategory::Campus,
        url: "https://xfzsf.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::AccountPasswordChange,
        key: CampusWebViewFlow::AccountPasswordChange.as_str(),
        display_name: "统一身份认证密码修改",
        display_name_key: "webview.identity.password_change",
        category: ServiceCategory::Identity,
        url: "https://id.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ElectronicFeeHall,
        key: CampusWebViewFlow::ElectronicFeeHall.as_str(),
        display_name: "电子收费大厅",
        display_name_key: "webview.finance.electronic_fee_hall",
        category: ServiceCategory::Campus,
        url: "https://sfdt.tsinghua.edu.cn/roam.jsp",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::TuitionInvoicePortal,
        key: CampusWebViewFlow::TuitionInvoicePortal.as_str(),
        display_name: "学费与住宿费电子发票",
        display_name_key: "webview.finance.tuition_invoice_portal",
        category: ServiceCategory::Campus,
        url: "https://xfzsf.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::VisitorTemporaryReport,
        key: CampusWebViewFlow::VisitorTemporaryReport.as_str(),
        display_name: "临时来访报备",
        display_name_key: "webview.campus.visitor_temporary_report",
        category: ServiceCategory::Campus,
        url: "https://visit.tsinghua.edu.cn/visitor/pc/sso",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::VisitorRelativesReport,
        key: CampusWebViewFlow::VisitorRelativesReport.as_str(),
        display_name: "亲友来访人员报备",
        display_name_key: "webview.campus.visitor_relatives_report",
        category: ServiceCategory::Campus,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=27277790547968",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::HukouService,
        key: CampusWebViewFlow::HukouService.as_str(),
        display_name: "集体户口服务",
        display_name_key: "webview.campus.hukou_service",
        category: ServiceCategory::Campus,
        url: "https://hkglfw.tsinghua.edu.cn/web/login",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CampusComplaintPortal,
        key: CampusWebViewFlow::CampusComplaintPortal.as_str(),
        display_name: "校园接诉即办",
        display_name_key: "webview.campus.complaint_portal",
        category: ServiceCategory::Campus,
        url: "https://thos.tsinghua.edu.cn/fp/view?m=fp#act=fp/jsjb",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LearningConsultBooking,
        key: CampusWebViewFlow::LearningConsultBooking.as_str(),
        display_name: "学习发展中心咨询预约",
        display_name_key: "webview.learning.consult_booking",
        category: ServiceCategory::Learning,
        url: "https://consult.learning.tsinghua.edu.cn/appointment",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LearningWorkshopBooking,
        key: CampusWebViewFlow::LearningWorkshopBooking.as_str(),
        display_name: "学习发展中心工作坊预约",
        display_name_key: "webview.learning.workshop_booking",
        category: ServiceCategory::Learning,
        url: "https://workshop.learning.tsinghua.edu.cn/web/index.php/introduction/index",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::TeachingBuildingStudyRoom,
        key: CampusWebViewFlow::TeachingBuildingStudyRoom.as_str(),
        display_name: "教学楼研讨间预约",
        display_name_key: "webview.learning.teaching_building_study_room",
        category: ServiceCategory::Learning,
        url: "https://jxlytj.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::HealthCheckupReport,
        key: CampusWebViewFlow::HealthCheckupReport.as_str(),
        display_name: "校医院健康体检查询",
        display_name_key: "webview.hospital.health_checkup_report",
        category: ServiceCategory::Campus,
        url: "http://166.111.5.254:8080/pdfReport/login",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CampusRegulationsSearch,
        key: CampusWebViewFlow::CampusRegulationsSearch.as_str(),
        display_name: "清华大学规章制度检索",
        display_name_key: "webview.information.campus_regulations_search",
        category: ServiceCategory::Information,
        url: "https://gzzdjs.tsinghua.edu.cn/index.html",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::PersonalDataArchive,
        key: CampusWebViewFlow::PersonalDataArchive.as_str(),
        display_name: "师生个人数据档案系统",
        display_name_key: "webview.information.personal_data_archive",
        category: ServiceCategory::Information,
        url: "https://idata.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ItsUserService,
        key: CampusWebViewFlow::ItsUserService.as_str(),
        display_name: "信息化用户服务与软件资源",
        display_name_key: "webview.network.its_user_service",
        category: ServiceCategory::Network,
        url: "https://its.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ArchiveDestinationQuery,
        key: CampusWebViewFlow::ArchiveDestinationQuery.as_str(),
        display_name: "人事档案去向查询",
        display_name_key: "webview.campus.archive_destination_query",
        category: ServiceCategory::Campus,
        url: "http://dagdzkf.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CareerProcedures,
        key: CampusWebViewFlow::CareerProcedures.as_str(),
        display_name: "个人就业手续办理",
        display_name_key: "webview.campus.career_procedures",
        category: ServiceCategory::Campus,
        url: "https://career.cic.tsinghua.edu.cn/xsglxt/f/jyxt/dwtz/studentIndex",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::DegreeApplication,
        key: CampusWebViewFlow::DegreeApplication.as_str(),
        display_name: "研究生学位申报",
        display_name_key: "webview.academic.degree_application",
        category: ServiceCategory::Academic,
        url: "https://zhjw.cic.tsinghua.edu.cn/cicmain.do?m=zyss_index",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::InfoAiAssistant,
        key: CampusWebViewFlow::InfoAiAssistant.as_str(),
        display_name: "清小搭 AI 问答",
        display_name_key: "webview.information.info_ai_assistant",
        category: ServiceCategory::Information,
        url: "https://info.tsinghua.edu.cn/f/chat",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ServiceHallOfflineMap,
        key: CampusWebViewFlow::ServiceHallOfflineMap.as_str(),
        display_name: "师生综合服务大厅线下导览",
        display_name_key: "webview.campus.service_hall_offline_map",
        category: ServiceCategory::Campus,
        url: "https://info.tsinghua.edu.cn/center/preview.html",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::GraduateCourseSelection,
        key: CampusWebViewFlow::GraduateCourseSelection.as_str(),
        display_name: "研究生选课",
        display_name_key: "webview.academic.graduate_course_selection",
        category: ServiceCategory::Academic,
        url: "https://zhjwxk.cic.tsinghua.edu.cn/xklogin.do",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::GraduateStatusChange,
        key: CampusWebViewFlow::GraduateStatusChange.as_str(),
        display_name: "研究生学籍异动与登记表",
        display_name_key: "webview.academic.graduate_status_change",
        category: ServiceCategory::Academic,
        url: "https://postgraduate.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ScholarshipAidApply,
        key: CampusWebViewFlow::ScholarshipAidApply.as_str(),
        display_name: "奖助学金申请",
        display_name_key: "webview.academic.scholarship_aid_apply",
        category: ServiceCategory::Academic,
        url: "https://sa.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::FinanceReimbursement,
        key: CampusWebViewFlow::FinanceReimbursement.as_str(),
        display_name: "自助报账系统",
        display_name_key: "webview.campus.finance_reimbursement",
        category: ServiceCategory::Campus,
        url: "https://wsbx.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::FinanceTravelPlatform,
        key: CampusWebViewFlow::FinanceTravelPlatform.as_str(),
        display_name: "差旅服务平台",
        display_name_key: "webview.campus.finance_travel_platform",
        category: ServiceCategory::Campus,
        url: "https://trip.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::FinanceApprovalSystem,
        key: CampusWebViewFlow::FinanceApprovalSystem.as_str(),
        display_name: "财务审批系统",
        display_name_key: "webview.campus.finance_approval_system",
        category: ServiceCategory::Campus,
        url: "https://thaccept.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ProcurementPlatform,
        key: CampusWebViewFlow::ProcurementPlatform.as_str(),
        display_name: "校内采购服务平台",
        display_name_key: "webview.campus.procurement_platform",
        category: ServiceCategory::Campus,
        url: "https://caigou.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ResearchManagementSystem,
        key: CampusWebViewFlow::ResearchManagementSystem.as_str(),
        display_name: "科研信息管理系统",
        display_name_key: "webview.academic.research_management_system",
        category: ServiceCategory::Academic,
        url: "https://kyxxglxt.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::TechTransferSystem,
        key: CampusWebViewFlow::TechTransferSystem.as_str(),
        display_name: "技术转移管理系统",
        display_name_key: "webview.academic.tech_transfer_system",
        category: ServiceCategory::Academic,
        url: "https://jszyglxt.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LabSafetySystem,
        key: CampusWebViewFlow::LabSafetySystem.as_str(),
        display_name: "实验室安全管理",
        display_name_key: "webview.campus.lab_safety_system",
        category: ServiceCategory::Campus,
        url: "https://labsafety2.sysc.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::EquipmentSharingPlatform,
        key: CampusWebViewFlow::EquipmentSharingPlatform.as_str(),
        display_name: "大型仪器共享服务平台",
        display_name_key: "webview.academic.equipment_sharing_platform",
        category: ServiceCategory::Academic,
        url: "https://yqgx.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CampusFacilityBooking,
        key: CampusWebViewFlow::CampusFacilityBooking.as_str(),
        display_name: "校园通用预约服务",
        display_name_key: "webview.campus.campus_facility_booking",
        category: ServiceCategory::Campus,
        url: "https://yuyue.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ForeignAffairsSystem,
        key: CampusWebViewFlow::ForeignAffairsSystem.as_str(),
        display_name: "外事项目管理系统",
        display_name_key: "webview.campus.foreign_affairs_system",
        category: ServiceCategory::Campus,
        url: "https://wsxmgl.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::DeepseekCampusService,
        key: CampusWebViewFlow::DeepseekCampusService.as_str(),
        display_name: "清华 DeepSeek 服务",
        display_name_key: "webview.learning.deepseek_campus_service",
        category: ServiceCategory::Learning,
        url: "https://madmodel.cs.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CampusComputePlatform,
        key: CampusWebViewFlow::CampusComputePlatform.as_str(),
        display_name: "校内算力平台",
        display_name_key: "webview.learning.campus_compute_platform",
        category: ServiceCategory::Learning,
        url: "https://easycompute.cs.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::StudentActivityApply,
        key: CampusWebViewFlow::StudentActivityApply.as_str(),
        display_name: "学生活动申请",
        display_name_key: "webview.campus.student_activity_apply",
        category: ServiceCategory::Campus,
        url: "https://oa.student.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::SecondTranscriptPortal,
        key: CampusWebViewFlow::SecondTranscriptPortal.as_str(),
        display_name: "第二成绩单系统",
        display_name_key: "webview.academic.second_transcript_portal",
        category: ServiceCategory::Academic,
        url: "https://transcript.student.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ElectronicBillDownload,
        key: CampusWebViewFlow::ElectronicBillDownload.as_str(),
        display_name: "电子票据下载",
        display_name_key: "webview.campus.electronic_bill_download",
        category: ServiceCategory::Campus,
        url: "https://dzpj.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ThuGitHosting,
        key: CampusWebViewFlow::ThuGitHosting.as_str(),
        display_name: "代码托管服务/清华 Git",
        display_name_key: "webview.learning.thu_git_hosting",
        category: ServiceCategory::Learning,
        url: "https://oauth.tsinghua.edu.cn/thu-oauth/inforoam?appid=DMTGFW&seq=0",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ThuOverleafLatex,
        key: CampusWebViewFlow::ThuOverleafLatex.as_str(),
        display_name: "在线协作 LaTeX/清华 Overleaf",
        display_name_key: "webview.learning.thu_overleaf_latex",
        category: ServiceCategory::Learning,
        url: "https://oauth.tsinghua.edu.cn/oidc/inforoam?appid=OVERLEAF&seq=0",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::AudioTranscriptionAssistant,
        key: CampusWebViewFlow::AudioTranscriptionAssistant.as_str(),
        display_name: "录音转文本及摘要助手",
        display_name_key: "webview.learning.audio_transcription_assistant",
        category: ServiceCategory::Learning,
        url: "https://lyzwbjzyzs.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::TunaMirrors,
        key: CampusWebViewFlow::TunaMirrors.as_str(),
        display_name: "开源软件下载 TUNA 镜像站",
        display_name_key: "webview.network.tuna_mirrors",
        category: ServiceCategory::Network,
        url: "https://mirrors.tuna.tsinghua.edu.cn",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ItFaultRepair,
        key: CampusWebViewFlow::ItFaultRepair.as_str(),
        display_name: "信息化业务咨询和故障报修",
        display_name_key: "webview.network.it_fault_repair",
        category: ServiceCategory::Network,
        url: "https://service.tsinghua.edu.cn/relax/sso/login",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::EduroamGuest,
        key: CampusWebViewFlow::EduroamGuest.as_str(),
        display_name: "eduroam 访客系统",
        display_name_key: "webview.network.eduroam_guest",
        category: ServiceCategory::Network,
        url: "https://oauth.tsinghua.edu.cn/thu-oauth/inforoam?appid=EDUROAM",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::TranscriptPrintApply,
        key: CampusWebViewFlow::TranscriptPrintApply.as_str(),
        display_name: "打印成绩单申请",
        display_name_key: "webview.academic.transcript_print_apply",
        category: ServiceCategory::Academic,
        url: "https://zhjw.cic.tsinghua.edu.cn/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::EnrollmentCertPrintApply,
        key: CampusWebViewFlow::EnrollmentCertPrintApply.as_str(),
        display_name: "打印在读证明申请",
        display_name_key: "webview.academic.enrollment_cert_print_apply",
        category: ServiceCategory::Academic,
        url: "https://zhjw.cic.tsinghua.edu.cn/cjddyb.v_zzfw_zzdy_zdzm_yjsdysq_yjs.do",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::DeferredExamApply,
        key: CampusWebViewFlow::DeferredExamApply.as_str(),
        display_name: "缓考申请",
        display_name_key: "webview.academic.deferred_exam_apply",
        category: ServiceCategory::Academic,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=d5f1531e-fc6f-484a-8fff-9d8869b4a5c7",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LibraryStudyRoomBooking,
        key: CampusWebViewFlow::LibraryStudyRoomBooking.as_str(),
        display_name: "图书馆研读间/研讨间预约",
        display_name_key: "webview.library.study_room_booking",
        category: ServiceCategory::Library,
        url: "https://cab.lib.tsinghua.edu.cn",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LibraryBorrowingPermission,
        key: CampusWebViewFlow::LibraryBorrowingPermission.as_str(),
        display_name: "图书馆借书权限开通",
        display_name_key: "webview.library.borrowing_permission",
        category: ServiceCategory::Library,
        url: "https://tempcard.lib.tsinghua.edu.cn/dispatcher?classid=perApply",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::StudentHonorAwardApply,
        key: CampusWebViewFlow::StudentHonorAwardApply.as_str(),
        display_name: "学生荣誉奖励申请系统",
        display_name_key: "webview.academic.student_honor_award_apply",
        category: ServiceCategory::Academic,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=4447287880101888",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::StudentSocialPractice,
        key: CampusWebViewFlow::StudentSocialPractice.as_str(),
        display_name: "研究生社会实践",
        display_name_key: "webview.academic.student_social_practice",
        category: ServiceCategory::Academic,
        url: "http://thshijian.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::IdeologicalPracticePlatform,
        key: CampusWebViewFlow::IdeologicalPracticePlatform.as_str(),
        display_name: "思政实践课程平台",
        display_name_key: "webview.learning.ideological_practice_platform",
        category: ServiceCategory::Learning,
        url: "https://szsj.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::OverseasShortTermStudy,
        key: CampusWebViewFlow::OverseasShortTermStudy.as_str(),
        display_name: "学生海外学习短期项目申请",
        display_name_key: "webview.academic.overseas_short_term_study",
        category: ServiceCategory::Academic,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=e48dfbbf-8284-4e85-a05a-320055264f45",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::DormHousingApply,
        key: CampusWebViewFlow::DormHousingApply.as_str(),
        display_name: "国内学生住宿申请及调整",
        display_name_key: "webview.campus.dorm_housing_apply",
        category: ServiceCategory::Campus,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=2146834331111424",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::GraduateOffCampusSubsidy,
        key: CampusWebViewFlow::GraduateOffCampusSubsidy.as_str(),
        display_name: "研究生不住宿专项补助申请",
        display_name_key: "webview.campus.graduate_off_campus_subsidy",
        category: ServiceCategory::Campus,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=629348058488832",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CampusCardAccessAuth,
        key: CampusWebViewFlow::CampusCardAccessAuth.as_str(),
        display_name: "校园卡门禁数据授权申请",
        display_name_key: "webview.campus_card.access_auth",
        category: ServiceCategory::CampusCard,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=10075733977296896",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::InfoMeetingRoomBooking,
        key: CampusWebViewFlow::InfoMeetingRoomBooking.as_str(),
        display_name: "会议室预定",
        display_name_key: "webview.campus.info_meeting_room_booking",
        category: ServiceCategory::Campus,
        url: "https://info.tsinghua.edu.cn/f/info/hysyd_fg/hysyd_hysb/list",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::MabeiSportsCompetition,
        key: CampusWebViewFlow::MabeiSportsCompetition.as_str(),
        display_name: "马杯体育竞赛系统",
        display_name_key: "webview.campus.mabei_sports_competition",
        category: ServiceCategory::Campus,
        url: "https://mbdxjf.tsinghua.edu.cn/login",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::HistoryMuseumBooking,
        key: CampusWebViewFlow::HistoryMuseumBooking.as_str(),
        display_name: "校史馆预约服务",
        display_name_key: "webview.campus.history_museum_booking",
        category: ServiceCategory::Campus,
        url: "https://thos.tsinghua.edu.cn/fp/visitService?service_id=2307907971641344",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::CampusGroupVisitBooking,
        key: CampusWebViewFlow::CampusGroupVisitBooking.as_str(),
        display_name: "校园参观团队预约",
        display_name_key: "webview.campus.campus_group_visit_booking",
        category: ServiceCategory::Campus,
        url: "https://campusvisit.tsinghua.edu.cn",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ThuIptv,
        key: CampusWebViewFlow::ThuIptv.as_str(),
        display_name: "清华 IPTV 电视观看",
        display_name_key: "webview.campus.thu_iptv",
        category: ServiceCategory::Campus,
        url: "https://iptv.tsinghua.edu.cn",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::FinanceComprehensivePortal,
        key: CampusWebViewFlow::FinanceComprehensivePortal.as_str(),
        display_name: "财务综合服务平台",
        display_name_key: "webview.campus.finance_comprehensive_portal",
        category: ServiceCategory::Campus,
        url: "https://cwc.tsinghua.edu.cn/cwjcpt/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::LabReagentManagement,
        key: CampusWebViewFlow::LabReagentManagement.as_str(),
        display_name: "试剂材料信息管理系统",
        display_name_key: "webview.academic.lab_reagent_management",
        category: ServiceCategory::Academic,
        url: "https://sjclxxgl.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::StateAssetsManagement,
        key: CampusWebViewFlow::StateAssetsManagement.as_str(),
        display_name: "国有资产管理系统",
        display_name_key: "webview.campus.state_assets_management",
        category: ServiceCategory::Campus,
        url: "https://gyzcglxt.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::PartyMemberManagement,
        key: CampusWebViewFlow::PartyMemberManagement.as_str(),
        display_name: "党员管理",
        display_name_key: "webview.campus.party_member_management",
        category: ServiceCategory::Campus,
        url: "http://dygl.cic.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::ThuSurveyPlatform,
        key: CampusWebViewFlow::ThuSurveyPlatform.as_str(),
        display_name: "清华调查问卷系统",
        display_name_key: "webview.information.thu_survey_platform",
        category: ServiceCategory::Information,
        url: "https://wenjuan.tsinghua.edu.cn/",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::PresidentMailbox,
        key: CampusWebViewFlow::PresidentMailbox.as_str(),
        display_name: "校领导信箱",
        display_name_key: "webview.information.president_mailbox",
        category: ServiceCategory::Information,
        url: "https://info.tsinghua.edu.cn/f/info/protal/route/P_JSSY_ZCDH_YJYFK_XLDXX",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::BanshiServiceSearch,
        key: CampusWebViewFlow::BanshiServiceSearch.as_str(),
        display_name: "清华办事检索",
        display_name_key: "webview.information.banshi_service_search",
        category: ServiceCategory::Information,
        url: "https://banshi.tsinghua.edu.cn/retrievepro_user",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::PersonalInfoMaintenance,
        key: CampusWebViewFlow::PersonalInfoMaintenance.as_str(),
        display_name: "个人信息维护",
        display_name_key: "webview.identity.personal_info_maintenance",
        category: ServiceCategory::Identity,
        url: "https://info.tsinghua.edu.cn/f/info/portal_fg/teacher/roamingToApp?yyfwid=96949577F3AA95150F9FA86B817291F5",
    },
    CampusWebViewEntry {
        flow: CampusWebViewFlow::AuthwebFullLoginLog,
        key: CampusWebViewFlow::AuthwebFullLoginLog.as_str(),
        display_name: "统一身份全量登录日志",
        display_name_key: "webview.identity.authweb_full_login_log",
        category: ServiceCategory::Identity,
        url: "https://info.tsinghua.edu.cn/f/info/portal_fg/teacher/roamingToApp?appid=AUTHWEB&target=/f/account/loginLog",
    },
];

/// Returns all canonical WebView-only entries for high-risk campus flows.
pub const fn canonical_webview_entries() -> &'static [CampusWebViewEntry] {
    CANONICAL_WEBVIEW_ENTRIES
}

/// Alias for [`canonical_webview_entries`] returning all high-risk / portal-only
/// WebView flows.
pub const fn high_risk_webview_flows() -> &'static [CampusWebViewEntry] {
    CANONICAL_WEBVIEW_ENTRIES
}

/// Returns the canonical WebView-only entry for a specific high-risk flow.
pub const fn canonical_webview_entry(flow: CampusWebViewFlow) -> &'static CampusWebViewEntry {
    match flow {
        CampusWebViewFlow::ElectricityRecharge => &CANONICAL_WEBVIEW_ENTRIES[0],
        CampusWebViewFlow::CampusCardQrTopUp => &CANONICAL_WEBVIEW_ENTRIES[1],
        CampusWebViewFlow::SportsOnlinePayment => &CANONICAL_WEBVIEW_ENTRIES[2],
        CampusWebViewFlow::HospitalRegistration => &CANONICAL_WEBVIEW_ENTRIES[3],
        CampusWebViewFlow::HospitalReimbursement => &CANONICAL_WEBVIEW_ENTRIES[4],
        CampusWebViewFlow::LogisticsRepair => &CANONICAL_WEBVIEW_ENTRIES[5],
        CampusWebViewFlow::LogisticsDining => &CANONICAL_WEBVIEW_ENTRIES[6],
        CampusWebViewFlow::LogisticsHotelBooking => &CANONICAL_WEBVIEW_ENTRIES[7],
        CampusWebViewFlow::TuitionAndDormPayment => &CANONICAL_WEBVIEW_ENTRIES[8],
        CampusWebViewFlow::AccountPasswordChange => &CANONICAL_WEBVIEW_ENTRIES[9],
        CampusWebViewFlow::ElectronicFeeHall => &CANONICAL_WEBVIEW_ENTRIES[10],
        CampusWebViewFlow::TuitionInvoicePortal => &CANONICAL_WEBVIEW_ENTRIES[11],
        CampusWebViewFlow::VisitorTemporaryReport => &CANONICAL_WEBVIEW_ENTRIES[12],
        CampusWebViewFlow::VisitorRelativesReport => &CANONICAL_WEBVIEW_ENTRIES[13],
        CampusWebViewFlow::HukouService => &CANONICAL_WEBVIEW_ENTRIES[14],
        CampusWebViewFlow::CampusComplaintPortal => &CANONICAL_WEBVIEW_ENTRIES[15],
        CampusWebViewFlow::LearningConsultBooking => &CANONICAL_WEBVIEW_ENTRIES[16],
        CampusWebViewFlow::LearningWorkshopBooking => &CANONICAL_WEBVIEW_ENTRIES[17],
        CampusWebViewFlow::TeachingBuildingStudyRoom => &CANONICAL_WEBVIEW_ENTRIES[18],
        CampusWebViewFlow::HealthCheckupReport => &CANONICAL_WEBVIEW_ENTRIES[19],
        CampusWebViewFlow::CampusRegulationsSearch => &CANONICAL_WEBVIEW_ENTRIES[20],
        CampusWebViewFlow::PersonalDataArchive => &CANONICAL_WEBVIEW_ENTRIES[21],
        CampusWebViewFlow::ItsUserService => &CANONICAL_WEBVIEW_ENTRIES[22],
        CampusWebViewFlow::ArchiveDestinationQuery => &CANONICAL_WEBVIEW_ENTRIES[23],
        CampusWebViewFlow::CareerProcedures => &CANONICAL_WEBVIEW_ENTRIES[24],
        CampusWebViewFlow::DegreeApplication => &CANONICAL_WEBVIEW_ENTRIES[25],
        CampusWebViewFlow::InfoAiAssistant => &CANONICAL_WEBVIEW_ENTRIES[26],
        CampusWebViewFlow::ServiceHallOfflineMap => &CANONICAL_WEBVIEW_ENTRIES[27],
        CampusWebViewFlow::GraduateCourseSelection => &CANONICAL_WEBVIEW_ENTRIES[28],
        CampusWebViewFlow::GraduateStatusChange => &CANONICAL_WEBVIEW_ENTRIES[29],
        CampusWebViewFlow::ScholarshipAidApply => &CANONICAL_WEBVIEW_ENTRIES[30],
        CampusWebViewFlow::FinanceReimbursement => &CANONICAL_WEBVIEW_ENTRIES[31],
        CampusWebViewFlow::FinanceTravelPlatform => &CANONICAL_WEBVIEW_ENTRIES[32],
        CampusWebViewFlow::FinanceApprovalSystem => &CANONICAL_WEBVIEW_ENTRIES[33],
        CampusWebViewFlow::ProcurementPlatform => &CANONICAL_WEBVIEW_ENTRIES[34],
        CampusWebViewFlow::ResearchManagementSystem => &CANONICAL_WEBVIEW_ENTRIES[35],
        CampusWebViewFlow::TechTransferSystem => &CANONICAL_WEBVIEW_ENTRIES[36],
        CampusWebViewFlow::LabSafetySystem => &CANONICAL_WEBVIEW_ENTRIES[37],
        CampusWebViewFlow::EquipmentSharingPlatform => &CANONICAL_WEBVIEW_ENTRIES[38],
        CampusWebViewFlow::CampusFacilityBooking => &CANONICAL_WEBVIEW_ENTRIES[39],
        CampusWebViewFlow::ForeignAffairsSystem => &CANONICAL_WEBVIEW_ENTRIES[40],
        CampusWebViewFlow::DeepseekCampusService => &CANONICAL_WEBVIEW_ENTRIES[41],
        CampusWebViewFlow::CampusComputePlatform => &CANONICAL_WEBVIEW_ENTRIES[42],
        CampusWebViewFlow::StudentActivityApply => &CANONICAL_WEBVIEW_ENTRIES[43],
        CampusWebViewFlow::SecondTranscriptPortal => &CANONICAL_WEBVIEW_ENTRIES[44],
        CampusWebViewFlow::ElectronicBillDownload => &CANONICAL_WEBVIEW_ENTRIES[45],
        CampusWebViewFlow::ThuGitHosting => &CANONICAL_WEBVIEW_ENTRIES[46],
        CampusWebViewFlow::ThuOverleafLatex => &CANONICAL_WEBVIEW_ENTRIES[47],
        CampusWebViewFlow::AudioTranscriptionAssistant => &CANONICAL_WEBVIEW_ENTRIES[48],
        CampusWebViewFlow::TunaMirrors => &CANONICAL_WEBVIEW_ENTRIES[49],
        CampusWebViewFlow::ItFaultRepair => &CANONICAL_WEBVIEW_ENTRIES[50],
        CampusWebViewFlow::EduroamGuest => &CANONICAL_WEBVIEW_ENTRIES[51],
        CampusWebViewFlow::TranscriptPrintApply => &CANONICAL_WEBVIEW_ENTRIES[52],
        CampusWebViewFlow::EnrollmentCertPrintApply => &CANONICAL_WEBVIEW_ENTRIES[53],
        CampusWebViewFlow::DeferredExamApply => &CANONICAL_WEBVIEW_ENTRIES[54],
        CampusWebViewFlow::LibraryStudyRoomBooking => &CANONICAL_WEBVIEW_ENTRIES[55],
        CampusWebViewFlow::LibraryBorrowingPermission => &CANONICAL_WEBVIEW_ENTRIES[56],
        CampusWebViewFlow::StudentHonorAwardApply => &CANONICAL_WEBVIEW_ENTRIES[57],
        CampusWebViewFlow::StudentSocialPractice => &CANONICAL_WEBVIEW_ENTRIES[58],
        CampusWebViewFlow::IdeologicalPracticePlatform => &CANONICAL_WEBVIEW_ENTRIES[59],
        CampusWebViewFlow::OverseasShortTermStudy => &CANONICAL_WEBVIEW_ENTRIES[60],
        CampusWebViewFlow::DormHousingApply => &CANONICAL_WEBVIEW_ENTRIES[61],
        CampusWebViewFlow::GraduateOffCampusSubsidy => &CANONICAL_WEBVIEW_ENTRIES[62],
        CampusWebViewFlow::CampusCardAccessAuth => &CANONICAL_WEBVIEW_ENTRIES[63],
        CampusWebViewFlow::InfoMeetingRoomBooking => &CANONICAL_WEBVIEW_ENTRIES[64],
        CampusWebViewFlow::MabeiSportsCompetition => &CANONICAL_WEBVIEW_ENTRIES[65],
        CampusWebViewFlow::HistoryMuseumBooking => &CANONICAL_WEBVIEW_ENTRIES[66],
        CampusWebViewFlow::CampusGroupVisitBooking => &CANONICAL_WEBVIEW_ENTRIES[67],
        CampusWebViewFlow::ThuIptv => &CANONICAL_WEBVIEW_ENTRIES[68],
        CampusWebViewFlow::FinanceComprehensivePortal => &CANONICAL_WEBVIEW_ENTRIES[69],
        CampusWebViewFlow::LabReagentManagement => &CANONICAL_WEBVIEW_ENTRIES[70],
        CampusWebViewFlow::StateAssetsManagement => &CANONICAL_WEBVIEW_ENTRIES[71],
        CampusWebViewFlow::PartyMemberManagement => &CANONICAL_WEBVIEW_ENTRIES[72],
        CampusWebViewFlow::ThuSurveyPlatform => &CANONICAL_WEBVIEW_ENTRIES[73],
        CampusWebViewFlow::PresidentMailbox => &CANONICAL_WEBVIEW_ENTRIES[74],
        CampusWebViewFlow::BanshiServiceSearch => &CANONICAL_WEBVIEW_ENTRIES[75],
        CampusWebViewFlow::PersonalInfoMaintenance => &CANONICAL_WEBVIEW_ENTRIES[76],
        CampusWebViewFlow::AuthwebFullLoginLog => &CANONICAL_WEBVIEW_ENTRIES[77],
    }
}

/// Returns the canonical WebView-only URL for a specific high-risk flow.
pub const fn canonical_webview_url(flow: CampusWebViewFlow) -> &'static str {
    canonical_webview_entry(flow).url
}

/// Looks up a canonical WebView-only entry by its stable string key.
pub fn canonical_webview_entry_by_key(key: &str) -> Option<&'static CampusWebViewEntry> {
    CampusWebViewFlow::from_key(key).map(canonical_webview_entry)
}

#[cfg(test)]
mod webview_catalog_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_high_risk_flow_has_a_unique_canonical_entry_and_valid_tsinghua_https_url() {
        assert_eq!(ALL_CAMPUS_WEBVIEW_FLOWS.len(), CANONICAL_WEBVIEW_ENTRIES.len());
        assert_eq!(high_risk_webview_flows().len(), 78);
        let mut keys = HashSet::new();
        for &flow in ALL_CAMPUS_WEBVIEW_FLOWS {
            let entry = canonical_webview_entry(flow);
            assert_eq!(entry.flow, flow);
            assert_eq!(entry.key, flow.as_str());
            assert!(!entry.display_name.is_empty());
            assert!(!entry.display_name_key.is_empty());
            assert!(keys.insert(entry.key), "duplicate key {}", entry.key);
            assert_eq!(CampusWebViewFlow::from_key(entry.key), Some(flow));
            assert_eq!(canonical_webview_entry_by_key(entry.key), Some(entry));
            assert_eq!(canonical_webview_url(flow), entry.url);

            if matches!(
                flow,
                CampusWebViewFlow::HealthCheckupReport
                    | CampusWebViewFlow::ArchiveDestinationQuery
                    | CampusWebViewFlow::StudentSocialPractice
                    | CampusWebViewFlow::PartyMemberManagement
                    | CampusWebViewFlow::ElectricityRecharge
            ) {
                let parsed = reqwest::Url::parse(entry.url)
                    .expect("legacy HTTP campus portal URL must parse cleanly");
                assert_eq!(parsed.scheme(), "http");
                let host = parsed.host_str().expect("legacy URL must have host");
                assert!(
                    host == "166.111.5.254" || host.ends_with(".tsinghua.edu.cn"),
                    "unexpected legacy host: {host}"
                );
            } else {
                let validated = crate::webview_session::validate_webview_target_url(entry.url)
                    .expect("canonical WebView URL must pass Tsinghua HTTPS validation");
                assert_eq!(validated.scheme(), "https");
            }
        }
    }

    #[test]
    fn canonical_urls_match_expected_high_risk_campus_hosts() {
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ElectricityRecharge),
            "http://myhome.tsinghua.edu.cn/web_netweb_user/recharge_ele.aspx"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::CampusCardQrTopUp),
            "https://card.tsinghua.edu.cn/wx/rechard/qrcode"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::SportsOnlinePayment),
            "https://50.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::HospitalRegistration),
            "https://hospital.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::HospitalReimbursement),
            "https://hospital.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LogisticsRepair),
            "https://93001.tsinghua.edu.cn/#/repair"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LogisticsDining),
            "https://93001.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LogisticsHotelBooking),
            "https://93001.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::TuitionAndDormPayment),
            "https://xfzsf.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::AccountPasswordChange),
            "https://id.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ElectronicFeeHall),
            "https://sfdt.tsinghua.edu.cn/roam.jsp"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::TuitionInvoicePortal),
            "https://xfzsf.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::VisitorTemporaryReport),
            "https://visit.tsinghua.edu.cn/visitor/pc/sso"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::VisitorRelativesReport),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=27277790547968"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::HukouService),
            "https://hkglfw.tsinghua.edu.cn/web/login"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::CampusComplaintPortal),
            "https://thos.tsinghua.edu.cn/fp/view?m=fp#act=fp/jsjb"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LearningConsultBooking),
            "https://consult.learning.tsinghua.edu.cn/appointment"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LearningWorkshopBooking),
            "https://workshop.learning.tsinghua.edu.cn/web/index.php/introduction/index"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::TeachingBuildingStudyRoom),
            "https://jxlytj.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::HealthCheckupReport),
            "http://166.111.5.254:8080/pdfReport/login"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::CampusRegulationsSearch),
            "https://gzzdjs.tsinghua.edu.cn/index.html"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::PersonalDataArchive),
            "https://idata.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ItsUserService),
            "https://its.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ArchiveDestinationQuery),
            "http://dagdzkf.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::CareerProcedures),
            "https://career.cic.tsinghua.edu.cn/xsglxt/f/jyxt/dwtz/studentIndex"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::DegreeApplication),
            "https://zhjw.cic.tsinghua.edu.cn/cicmain.do?m=zyss_index"
        );
        assert!(canonical_webview_entry_by_key("unknown_flow").is_none());
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ThuGitHosting),
            "https://oauth.tsinghua.edu.cn/thu-oauth/inforoam?appid=DMTGFW&seq=0"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ThuOverleafLatex),
            "https://oauth.tsinghua.edu.cn/oidc/inforoam?appid=OVERLEAF&seq=0"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::AudioTranscriptionAssistant),
            "https://lyzwbjzyzs.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::TunaMirrors),
            "https://mirrors.tuna.tsinghua.edu.cn"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ItFaultRepair),
            "https://service.tsinghua.edu.cn/relax/sso/login"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::EduroamGuest),
            "https://oauth.tsinghua.edu.cn/thu-oauth/inforoam?appid=EDUROAM"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::TranscriptPrintApply),
            "https://zhjw.cic.tsinghua.edu.cn/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::EnrollmentCertPrintApply),
            "https://zhjw.cic.tsinghua.edu.cn/cjddyb.v_zzfw_zzdy_zdzm_yjsdysq_yjs.do"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::DeferredExamApply),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=d5f1531e-fc6f-484a-8fff-9d8869b4a5c7"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LibraryStudyRoomBooking),
            "https://cab.lib.tsinghua.edu.cn"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LibraryBorrowingPermission),
            "https://tempcard.lib.tsinghua.edu.cn/dispatcher?classid=perApply"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::StudentHonorAwardApply),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=4447287880101888"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::StudentSocialPractice),
            "http://thshijian.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::IdeologicalPracticePlatform),
            "https://szsj.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::OverseasShortTermStudy),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=e48dfbbf-8284-4e85-a05a-320055264f45"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::DormHousingApply),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=2146834331111424"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::GraduateOffCampusSubsidy),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=629348058488832"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::CampusCardAccessAuth),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=10075733977296896"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::InfoMeetingRoomBooking),
            "https://info.tsinghua.edu.cn/f/info/hysyd_fg/hysyd_hysb/list"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::MabeiSportsCompetition),
            "https://mbdxjf.tsinghua.edu.cn/login"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::HistoryMuseumBooking),
            "https://thos.tsinghua.edu.cn/fp/visitService?service_id=2307907971641344"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::CampusGroupVisitBooking),
            "https://campusvisit.tsinghua.edu.cn"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ThuIptv),
            "https://iptv.tsinghua.edu.cn"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::FinanceComprehensivePortal),
            "https://cwc.tsinghua.edu.cn/cwjcpt/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::LabReagentManagement),
            "https://sjclxxgl.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::StateAssetsManagement),
            "https://gyzcglxt.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::PartyMemberManagement),
            "http://dygl.cic.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::ThuSurveyPlatform),
            "https://wenjuan.tsinghua.edu.cn/"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::PresidentMailbox),
            "https://info.tsinghua.edu.cn/f/info/protal/route/P_JSSY_ZCDH_YJYFK_XLDXX"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::BanshiServiceSearch),
            "https://banshi.tsinghua.edu.cn/retrievepro_user"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::PersonalInfoMaintenance),
            "https://info.tsinghua.edu.cn/f/info/portal_fg/teacher/roamingToApp?yyfwid=96949577F3AA95150F9FA86B817291F5"
        );
        assert_eq!(
            canonical_webview_url(CampusWebViewFlow::AuthwebFullLoginLog),
            "https://info.tsinghua.edu.cn/f/info/portal_fg/teacher/roamingToApp?appid=AUTHWEB&target=/f/account/loginLog"
        );
    }
}
