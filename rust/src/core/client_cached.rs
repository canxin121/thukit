//! Policy-aware cached read extensions (`*_with_policy`) and write-invalidation
//! helpers for [`Client`] and [`crate::client_extra`] sub-clients, backed by
//! [`crate::service_cache::ServiceCache`].
//!
//! Only DTOs that already derive `serde::Serialize + serde::Deserialize + Clone`
//! are wired through [`ServiceCache`].
//!
//! ## Minimal wiring hooks required in existing modules
//! - `lib.rs`:
//!   - add `pub mod service_cache;`
//!   - add `pub mod client_cached;`
//! - `client.rs` (on `Client`):
//!   - add `pub(crate) service_cache: crate::service_cache::ServiceCache,`
//!   - add `pub fn service_cache(&self) -> &crate::service_cache::ServiceCache { &self.service_cache }`
//!   - add `pub(crate) fn current_cache_scope(&self) -> crate::service_cache::CacheScope`
//!     returning `CacheScope::Account(username)` if authenticated or
//!     `CacheScope::Account("__anonymous__".to_owned())` otherwise
//! - `client_extra.rs`:
//!   - add `pub(crate) service_cache: &'client crate::service_cache::ServiceCache`
//!     on `HallClient`, `CareerClient`, `LibraryTrafficClient`, `DiscoverLibClient`,
//!     `CloudClient`, `YuketangClient`, `MailClient`, `SportsVenueClient`,
//!     `LearnWriteClient`, and `LibraryRoomWriteClient`
//!   - add `pub(crate) cache_scope: crate::service_cache::CacheScope` on the
//!     account-scoped sub-clients (`DiscoverLibClient`, `CloudClient`,
//!     `YuketangClient`, `MailClient`, `SportsVenueClient`, `LearnWriteClient`,
//!     `LibraryRoomWriteClient`) and populate both fields in the corresponding
//!     `Client` accessor methods.

use crate::services::campus::campus_bus_read::CampusBusSnapshot;
use crate::{
    career_read::{CareerJob, CareerTalk},
    client::Client,
    client_extra::{CampusBusClient, 
        CareerClient, CloudClient, DiscoverLibClient, HallClient, LearnWriteClient,
        LibraryRoomWriteClient, LibraryTrafficClient, MailClient, SportsVenueClient,
        YuketangClient,
    },
    cloud_read::{CloudDirEntry, CloudLibrary, CloudServerInfo},
    discover_lib_read::{
        DiscoverScope, DiscoverSearchOptions, DiscoverSearchPage, LibraryLoanPage,
    },
    error::{Error, ErrorCode, Service},
    hall_read::{HallChannel, HallEventDetail, HallEventPage, HallEventSummary},
    learn_write::{
        LearnAnnouncementReadReceipt, LearnCreateDiscussionRequest, LearnHomeworkSubmission,
        LearnReplyDiscussionRequest, LearnWriteReceipt,
    },
    library_room_write::{
        LibraryRoomBookReceipt, LibraryRoomBookRequest, LibraryRoomCancelReceipt,
        LibraryRoomCancelRequest,
    },
    library_traffic_read::{LibraryBuildingSeats, LibraryOccupancySnapshot},
    mail_read::{MailFolder, MailMessageListPage},
    read::{ReadPolicy, ReadResult},
    service_cache::{CacheReadError, CacheScope, CacheTier},
    sports_read::{VenueCreditRecord, VenueHistoryRecord},
    sports_write::{
        VenueAddReserveReceipt, VenueAddReserveRequest, VenueCancelReserveReceipt,
    },
    yuketang_read::{YuketangCourse, YuketangUserInfo},
};

/// Canonical cache TTLs and [`CacheTier`] assignments for every campus domain.
pub mod cache_tiers {
    use std::time::Duration;

    use crate::service_cache::CacheTier;

    /// Long persistent cache TTL (12 hours) for slow-changing academic and
    /// directory data.
    pub const LONG_TTL: Duration = Duration::from_secs(12 * 60 * 60);

    /// Medium persistent cache TTL (30 minutes) for semi-dynamic campus
    /// services.
    pub const MEDIUM_TTL: Duration = Duration::from_secs(30 * 60);

    /// Short memory-only cache TTL (90 seconds) for volatile real-time or
    /// transactional campus data.
    pub const SHORT_MEMORY_TTL: Duration = Duration::from_secs(90);

    // Long persistent tiers (12 hours)
    pub const PROGRAM: CacheTier = CacheTier::LongPersistent(LONG_TTL);
    pub const GRADES: CacheTier = CacheTier::LongPersistent(LONG_TTL);
    pub const EXAMS: CacheTier = CacheTier::LongPersistent(LONG_TTL);
    pub const SCHEDULE: CacheTier = CacheTier::LongPersistent(LONG_TTL);
    pub const CAMPUS_BUS: CacheTier = CacheTier::LongPersistent(LONG_TTL);
    pub const DISCOVER_LIB_SCOPES: CacheTier = CacheTier::LongPersistent(LONG_TTL);
    pub const COURSE_SELECTION: CacheTier = CacheTier::LongPersistent(LONG_TTL);

    // Medium persistent tiers (30 minutes)
    pub const LEARN: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const HALL: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const CAREER: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const CLOUD: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const YUKETANG: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const BANK: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const INVOICE: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const ASSESSMENT: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);
    pub const DISCOVER_LIB_SEARCH: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);

    // Short persistent tiers (persisted to L2 disk so cold start renders immediately,
    // with short freshness windows for automatic background revalidation).
    pub const LIBRARY_TRAFFIC: CacheTier = CacheTier::MediumPersistent(Duration::from_secs(5 * 60));
    pub const CAMPUS_CARD: CacheTier = CacheTier::MediumPersistent(Duration::from_secs(60 * 60));
    pub const ELECTRICITY: CacheTier = CacheTier::MediumPersistent(Duration::from_secs(60 * 60));
    pub const RESERVATIONS: CacheTier = CacheTier::MediumPersistent(Duration::from_secs(10 * 60));
    pub const SPORTS_RECORDS: CacheTier = CacheTier::MediumPersistent(Duration::from_secs(10 * 60));
    pub const MAIL: CacheTier = CacheTier::MediumPersistent(Duration::from_secs(5 * 60));
    pub const LAUNDRY_BUILDINGS: CacheTier = CacheTier::LongPersistent(LONG_TTL);
    pub const LAUNDRY_ROOMS: CacheTier = CacheTier::MediumPersistent(Duration::from_secs(2 * 60));
    pub const WATER_USER: CacheTier = CacheTier::MediumPersistent(MEDIUM_TTL);

    pub fn dynamic_tier(base: CacheTier, override_secs: Option<u64>) -> CacheTier {
        match (base, override_secs) {
            (CacheTier::LongPersistent(_), Some(secs)) => {
                CacheTier::LongPersistent(Duration::from_secs(secs))
            }
            (CacheTier::MediumPersistent(_), Some(secs)) => {
                CacheTier::MediumPersistent(Duration::from_secs(secs))
            }
            (CacheTier::ShortMemory(_), Some(secs)) => {
                CacheTier::ShortMemory(Duration::from_secs(secs))
            }
            _ => base,
        }
    }
}

/// Canonical cache key prefixes shared between cached reads and write
/// invalidation helpers.
pub mod cache_keys {
    pub const HALL_PREFIX: &str = "hall:";
    pub const CAREER_PREFIX: &str = "career:";
    pub const LIBRARY_TRAFFIC_PREFIX: &str = "library_traffic:";
    pub const DISCOVER_LIB_PREFIX: &str = "discover_lib:";
    pub const DISCOVER_LIB_LOANS_PREFIX: &str = "discover_lib:loans:";
    pub const CLOUD_PREFIX: &str = "cloud:";
    pub const YUKETANG_PREFIX: &str = "yuketang:";
    pub const MAIL_PREFIX: &str = "mail:";
    pub const SPORTS_VENUE_PREFIX: &str = "sports_venue:";
    pub const LEARN_PREFIX: &str = "learn:";
    pub const LIBRARY_ROOM_PREFIX: &str = "library_room:";
    pub const RESERVATIONS_PREFIX: &str = "reservations:";
}

/// Maps a [`CacheReadError`] from [`crate::service_cache::ServiceCache`] into
/// the public SDK [`Error`] type.
pub(crate) fn map_cache_err(service: Service, err: CacheReadError<Error>) -> Error {
    match err {
        CacheReadError::CacheMiss => Error::new(service, ErrorCode::CacheMiss),
        CacheReadError::Live(error) => error,
    }
}

/// Percent-encodes arbitrary string key segments so structured cache keys are
/// collision-free and safe across memory and disk backends.
pub(crate) fn encode_key_part(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Client-level cache management
// ---------------------------------------------------------------------------

impl Client {
    /// Clears all entries across all scopes in the client's service cache.
    pub fn clear_service_cache(&self) {
        self.service_cache().clear_all();
    }

    /// Clears all cached entries belonging to the currently active account
    /// scope while preserving public campus cache entries.
    pub fn clear_account_service_cache(&self) {
        if let CacheScope::Account(account) = self.current_cache_scope() {
            self.service_cache().clear_account(&account);
        }
    }

    /// Invalidates all entries matching `key_prefix` under both the current
    /// account scope and [`CacheScope::Public`].
    pub fn invalidate_service_cache(&self, key_prefix: &str) {
        let scope = self.current_cache_scope();
        let cache = self.service_cache();
        cache.invalidate_prefix(&scope, key_prefix);
        cache.invalidate_prefix(&CacheScope::Public, key_prefix);
    }
}

// ---------------------------------------------------------------------------
// HallClient
// ---------------------------------------------------------------------------

impl HallClient<'_> {
    /// Policy-aware cached variant of [`HallClient::recent_events`].
    pub async fn recent_events_with_policy(
        &mut self,
        channel: HallChannel,
        top: usize,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<HallEventSummary>>, Error> {
        let cache = self.service_cache;
        let key = format!("hall:recent_events:ch={}:top={top}", channel.id());
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::HALL, cache.ttl_config().hall_secs),
                policy,
                || self.recent_events(channel, top),
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }

    /// Policy-aware cached variant of [`HallClient::calendar`].
    pub async fn calendar_with_policy(
        &mut self,
        year_month: &str,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<HallEventSummary>>, Error> {
        let cache = self.service_cache;
        let key = format!("hall:calendar:ym={}", encode_key_part(year_month));
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::HALL, cache.ttl_config().hall_secs),
                policy,
                || self.calendar(year_month),
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }

    /// Policy-aware cached variant of [`HallClient::schedule`].
    pub async fn schedule_with_policy(
        &mut self,
        page: u32,
        policy: ReadPolicy,
    ) -> Result<ReadResult<HallEventPage>, Error> {
        let cache = self.service_cache;
        let key = format!("hall:schedule:page={page}");
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::HALL, cache.ttl_config().hall_secs),
                policy,
                || self.schedule(page),
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }

    /// Policy-aware cached variant of [`HallClient::event_detail`].
    pub async fn event_detail_with_policy(
        &mut self,
        event_id: u64,
        policy: ReadPolicy,
    ) -> Result<ReadResult<HallEventDetail>, Error> {
        let cache = self.service_cache;
        let key = format!("hall:event_detail:id={event_id}");
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::HALL, cache.ttl_config().hall_secs),
                policy,
                || self.event_detail(event_id),
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }
}

// ---------------------------------------------------------------------------
// CareerClient
// ---------------------------------------------------------------------------

impl CareerClient<'_> {
    /// Policy-aware cached variant of [`CareerClient::today_fairs`].
    pub async fn today_fairs_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<CareerTalk>>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "career:today_fairs",
                cache_tiers::dynamic_tier(cache_tiers::CAREER, cache.ttl_config().career_secs),
                policy,
                || self.today_fairs(),
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }

    /// Policy-aware cached variant of [`CareerClient::day_events`].
    pub async fn day_events_with_policy(
        &mut self,
        date: &str,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<CareerTalk>>, Error> {
        let cache = self.service_cache;
        let key = format!("career:day_events:date={}", encode_key_part(date));
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::CAREER, cache.ttl_config().career_secs),
                policy,
                || self.day_events(date),
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }

    /// Policy-aware cached variant of [`CareerClient::job_posts_page`].
    pub async fn job_posts_page_with_policy(
        &mut self,
        page: u32,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<CareerJob>>, Error> {
        let cache = self.service_cache;
        let key = format!("career:job_posts:page={page}");
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::CAREER, cache.ttl_config().career_secs),
                policy,
                || self.job_posts_page(page),
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }
}

// ---------------------------------------------------------------------------
// LibraryTrafficClient
// ---------------------------------------------------------------------------

impl LibraryTrafficClient<'_> {
    /// Policy-aware cached variant of [`LibraryTrafficClient::realtime_count`].
    pub async fn realtime_count_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<(u32, u32)>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "library_traffic:realtime_count",
                cache_tiers::dynamic_tier(cache_tiers::LIBRARY_TRAFFIC, cache.ttl_config().library_traffic_secs),
                policy,
                || self.realtime_count(),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }

    /// Policy-aware cached variant of [`LibraryTrafficClient::inside_count`].
    pub async fn inside_count_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<u32>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "library_traffic:inside_count",
                cache_tiers::dynamic_tier(cache_tiers::LIBRARY_TRAFFIC, cache.ttl_config().library_traffic_secs),
                policy,
                || self.inside_count(),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }

    /// Policy-aware cached variant of [`LibraryTrafficClient::seat_overview`].
    pub async fn seat_overview_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<LibraryBuildingSeats>>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "library_traffic:seat_overview",
                cache_tiers::dynamic_tier(cache_tiers::LIBRARY_TRAFFIC, cache.ttl_config().library_traffic_secs),
                policy,
                || self.seat_overview(),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }

    /// Policy-aware cached variant of [`LibraryTrafficClient::snapshot`].
    pub async fn snapshot_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<LibraryOccupancySnapshot>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "library_traffic:snapshot",
                cache_tiers::dynamic_tier(cache_tiers::LIBRARY_TRAFFIC, cache.ttl_config().library_traffic_secs),
                policy,
                || self.snapshot(),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }
}

// ---------------------------------------------------------------------------
// DiscoverLibClient
// ---------------------------------------------------------------------------

impl DiscoverLibClient<'_> {
    /// Policy-aware cached variant of [`DiscoverLibClient::scopes`].
    pub async fn scopes_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<DiscoverScope>>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "discover_lib:scopes",
                cache_tiers::dynamic_tier(cache_tiers::DISCOVER_LIB_SCOPES, cache.ttl_config().discover_lib_secs),
                policy,
                || self.scopes(),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }

    /// Policy-aware cached variant of [`DiscoverLibClient::search`].
    pub async fn search_with_policy(
        &mut self,
        keyword: &str,
        options: &DiscoverSearchOptions,
        policy: ReadPolicy,
    ) -> Result<ReadResult<DiscoverSearchPage>, Error> {
        let cache = self.service_cache;
        let key = format!(
            "discover_lib:search:q={}:scope={}:sort={}:inc={}:offset={}:size={}",
            encode_key_part(keyword),
            encode_key_part(&options.scope),
            encode_key_part(&options.sort),
            encode_key_part(&options.q_include),
            options.offset,
            options.page_size,
        );
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::DISCOVER_LIB_SEARCH, cache.ttl_config().discover_lib_secs),
                policy,
                || self.search(keyword, options),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }

    /// Policy-aware cached variant of [`DiscoverLibClient::loans`].
    pub async fn loans_with_policy(
        &mut self,
        offset: u32,
        bulk: u32,
        policy: ReadPolicy,
    ) -> Result<ReadResult<LibraryLoanPage>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        let key = format!("discover_lib:loans:offset={offset}:bulk={bulk}");
        cache
            .read_with_policy(
                &scope,
                &key,
                cache_tiers::RESERVATIONS,
                policy,
                || self.loans(offset, bulk),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }

    /// Policy-aware cached variant of [`DiscoverLibClient::alma_holdings`].
    pub async fn alma_holdings_with_policy(
        &mut self,
        mms_id_or_url: &str,
        policy: ReadPolicy,
    ) -> Result<ReadResult<crate::services::library::discover_lib_read::AlmaHoldingsReport>, Error> {
        let cache = self.service_cache;
        let key = format!("discover_lib:alma_holdings:{}", mms_id_or_url.trim());
        cache
            .read_with_policy(
                &CacheScope::Public,
                &key,
                cache_tiers::dynamic_tier(
                    cache_tiers::DISCOVER_LIB_SEARCH,
                    cache.ttl_config().discover_lib_secs,
                ),
                policy,
                || self.alma_holdings(mms_id_or_url),
            )
            .await
            .map_err(|err| map_cache_err(Service::Library, err))
    }

    /// Invalidates cached active-loan pages for the current account after a
    /// renewal or hold mutation.
    pub fn invalidate_loans_cache(&self) {
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::DISCOVER_LIB_LOANS_PREFIX);
    }
}

// ---------------------------------------------------------------------------
// CampusBusClient
// ---------------------------------------------------------------------------

impl CampusBusClient<'_> {
    /// Policy-aware cached variant of [`CampusBusClient::live_or_fallback`].
    pub async fn live_or_fallback_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<CampusBusSnapshot>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "campus_bus:live_or_fallback",
                cache_tiers::CAMPUS_BUS,
                policy,
                || async { Ok::<CampusBusSnapshot, Error>(self.live_or_fallback().await) },
            )
            .await
            .map_err(|err| map_cache_err(Service::News, err))
    }
}

// ---------------------------------------------------------------------------
// CloudClient
// ---------------------------------------------------------------------------

impl CloudClient<'_> {
    /// Policy-aware cached variant of [`CloudClient::server_info`].
    pub async fn server_info_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<CloudServerInfo>, Error> {
        let cache = self.service_cache;
        cache
            .read_with_policy(
                &CacheScope::Public,
                "cloud:server_info",
                cache_tiers::dynamic_tier(cache_tiers::CLOUD, cache.ttl_config().cloud_secs),
                policy,
                || self.server_info(),
            )
            .await
            .map_err(|err| map_cache_err(Service::ServiceHall, err))
    }

    /// Policy-aware cached variant of [`CloudClient::repos`].
    pub async fn repos_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<CloudLibrary>>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        cache
            .read_with_policy(
                &scope,
                "cloud:repos",
                cache_tiers::dynamic_tier(cache_tiers::CLOUD, cache.ttl_config().cloud_secs),
                policy,
                || self.repos(),
            )
            .await
            .map_err(|err| map_cache_err(Service::ServiceHall, err))
    }

    /// Policy-aware cached variant of [`CloudClient::list_dir`].
    pub async fn list_dir_with_policy(
        &mut self,
        repo_id: &str,
        path: &str,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<CloudDirEntry>>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        let key = format!(
            "cloud:dir:repo={}:path={}",
            encode_key_part(repo_id),
            encode_key_part(path),
        );
        cache
            .read_with_policy(
                &scope,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::CLOUD, cache.ttl_config().cloud_secs),
                policy,
                || self.list_dir(repo_id, path),
            )
            .await
            .map_err(|err| map_cache_err(Service::ServiceHall, err))
    }

    /// Invalidates all cached Cloud Drive entries for the current account.
    pub fn invalidate_cloud_cache(&self) {
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::CLOUD_PREFIX);
    }
}

// ---------------------------------------------------------------------------
// YuketangClient
// ---------------------------------------------------------------------------

impl YuketangClient<'_> {
    /// Policy-aware cached variant of [`YuketangClient::user_info`].
    pub async fn user_info_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<YuketangUserInfo>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        cache
            .read_with_policy(
                &scope,
                "yuketang:user_info",
                cache_tiers::dynamic_tier(cache_tiers::YUKETANG, cache.ttl_config().yuketang_secs),
                policy,
                || self.user_info(),
            )
            .await
            .map_err(|err| map_cache_err(Service::Learn, err))
    }

    /// Policy-aware cached variant of [`YuketangClient::courses`].
    pub async fn courses_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<YuketangCourse>>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        cache
            .read_with_policy(
                &scope,
                "yuketang:courses",
                cache_tiers::dynamic_tier(cache_tiers::YUKETANG, cache.ttl_config().yuketang_secs),
                policy,
                || self.courses(),
            )
            .await
            .map_err(|err| map_cache_err(Service::Learn, err))
    }
}

// ---------------------------------------------------------------------------
// MailClient
// ---------------------------------------------------------------------------

impl MailClient<'_> {
    /// Policy-aware cached variant of [`MailClient::folders`].
    pub async fn folders_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<MailFolder>>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        cache
            .read_with_policy(
                &scope,
                "mail:folders",
                cache_tiers::dynamic_tier(cache_tiers::MAIL, cache.ttl_config().mail_secs),
                policy,
                || self.folders(),
            )
            .await
            .map_err(|err| map_cache_err(Service::ServiceHall, err))
    }

    /// Policy-aware cached variant of [`MailClient::messages`].
    pub async fn messages_with_policy(
        &mut self,
        folder_id: i64,
        start: u32,
        limit: u32,
        policy: ReadPolicy,
    ) -> Result<ReadResult<MailMessageListPage>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        let key = format!("mail:messages:folder={folder_id}:start={start}:limit={limit}");
        cache
            .read_with_policy(
                &scope,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::MAIL, cache.ttl_config().mail_secs),
                policy,
                || self.messages(folder_id, start, limit),
            )
            .await
            .map_err(|err| map_cache_err(Service::ServiceHall, err))
    }

    /// Invalidates all cached mailbox folders and message pages for the
    /// current account.
    pub fn invalidate_mail_cache(&self) {
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::MAIL_PREFIX);
    }
}

// ---------------------------------------------------------------------------
// SportsVenueClient (cached reads + write invalidation)
// ---------------------------------------------------------------------------

impl SportsVenueClient<'_> {
    /// Policy-aware cached variant of [`SportsVenueClient::user_credit`].
    pub async fn user_credit_with_policy(
        &mut self,
        page_num: u32,
        page_size: u32,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<VenueCreditRecord>>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        let key = format!("sports_venue:user_credit:page={page_num}:size={page_size}");
        cache
            .read_with_policy(
                &scope,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::SPORTS_RECORDS, cache.ttl_config().sports_secs),
                policy,
                || self.user_credit(page_num, page_size),
            )
            .await
            .map_err(|err| map_cache_err(Service::Sports, err))
    }

    /// Policy-aware cached variant of [`SportsVenueClient::history_records`].
    pub async fn history_records_with_policy(
        &mut self,
        year: &str,
        start_date: &str,
        end_date: &str,
        page_num: u32,
        page_size: u32,
        policy: ReadPolicy,
    ) -> Result<ReadResult<Vec<VenueHistoryRecord>>, Error> {
        let cache = self.service_cache;
        let scope = self.cache_scope.clone();
        let key = format!(
            "sports_venue:history:year={}:start={}:end={}:page={page_num}:size={page_size}",
            encode_key_part(year),
            encode_key_part(start_date),
            encode_key_part(end_date),
        );
        cache
            .read_with_policy(
                &scope,
                &key,
                cache_tiers::dynamic_tier(cache_tiers::SPORTS_RECORDS, cache.ttl_config().sports_secs),
                policy,
                || self.history_records(year, start_date, end_date, page_num, page_size),
            )
            .await
            .map_err(|err| map_cache_err(Service::Sports, err))
    }

    /// Invalidates cached sports-venue credit, history, and reservation
    /// entries for the current account.
    pub fn invalidate_records_cache(&self) {
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::SPORTS_VENUE_PREFIX);
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::RESERVATIONS_PREFIX);
    }

    /// Submits a venue reservation via [`SportsVenueClient::add_reserve`] and
    /// invalidates the corresponding read caches on success.
    pub async fn add_reserve_and_invalidate(
        &mut self,
        req: &VenueAddReserveRequest,
    ) -> Result<VenueAddReserveReceipt, Error> {
        let receipt = self.add_reserve(req).await?;
        self.invalidate_records_cache();
        Ok(receipt)
    }

    /// Cancels a venue reservation via [`SportsVenueClient::cancel_reserve`]
    /// and invalidates the corresponding read caches on success.
    pub async fn cancel_reserve_and_invalidate(
        &mut self,
        resv_uuid: &str,
    ) -> Result<VenueCancelReserveReceipt, Error> {
        let receipt = self.cancel_reserve(resv_uuid).await?;
        self.invalidate_records_cache();
        Ok(receipt)
    }
}

// ---------------------------------------------------------------------------
// LearnWriteClient (write invalidation)
// ---------------------------------------------------------------------------

impl LearnWriteClient<'_> {
    /// Invalidates cached Web Learning entries for the current account.
    pub fn invalidate_learn_cache(&self) {
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::LEARN_PREFIX);
    }

    /// Submits homework via [`LearnWriteClient::submit_homework`] and
    /// invalidates the account's Learn read cache on success.
    pub async fn submit_homework_and_invalidate(
        &mut self,
        submission: &LearnHomeworkSubmission,
    ) -> Result<LearnWriteReceipt, Error> {
        let receipt = self.submit_homework(submission).await?;
        self.invalidate_learn_cache();
        Ok(receipt)
    }

    /// Creates a discussion post via [`LearnWriteClient::create_discussion_post`]
    /// and invalidates the account's Learn read cache on success.
    pub async fn create_discussion_post_and_invalidate(
        &mut self,
        post: &LearnCreateDiscussionRequest,
    ) -> Result<LearnWriteReceipt, Error> {
        let receipt = self.create_discussion_post(post).await?;
        self.invalidate_learn_cache();
        Ok(receipt)
    }

    /// Replies to a discussion post via [`LearnWriteClient::reply_discussion`]
    /// and invalidates the account's Learn read cache on success.
    pub async fn reply_discussion_and_invalidate(
        &mut self,
        reply: &LearnReplyDiscussionRequest,
    ) -> Result<LearnWriteReceipt, Error> {
        let receipt = self.reply_discussion(reply).await?;
        self.invalidate_learn_cache();
        Ok(receipt)
    }

    /// Marks an announcement read via [`LearnWriteClient::mark_announcement_read`]
    /// and invalidates the account's Learn read cache on success.
    pub async fn mark_announcement_read_and_invalidate(
        &mut self,
        course_id: &str,
        announcement_id: &str,
    ) -> Result<LearnAnnouncementReadReceipt, Error> {
        let receipt = self
            .mark_announcement_read(course_id, announcement_id)
            .await?;
        self.invalidate_learn_cache();
        Ok(receipt)
    }

    /// Favorites or unfavorites an announcement via
    /// [`LearnWriteClient::set_announcement_favorite`] and invalidates the
    /// account's Learn read cache on success.
    pub async fn set_announcement_favorite_and_invalidate(
        &mut self,
        announcement_id: &str,
        favorited: bool,
    ) -> Result<bool, Error> {
        let state = self
            .set_announcement_favorite(announcement_id, favorited)
            .await?;
        self.invalidate_learn_cache();
        Ok(state)
    }
}

// ---------------------------------------------------------------------------
// LibraryRoomWriteClient (write invalidation)
// ---------------------------------------------------------------------------

impl LibraryRoomWriteClient<'_> {
    /// Invalidates cached study-room reservation entries for the current
    /// account as well as public library-traffic occupancy caches.
    pub fn invalidate_reservations_cache(&self) {
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::LIBRARY_ROOM_PREFIX);
        self.service_cache
            .invalidate_prefix(&self.cache_scope, cache_keys::RESERVATIONS_PREFIX);
        self.service_cache
            .invalidate_prefix(&CacheScope::Public, cache_keys::LIBRARY_TRAFFIC_PREFIX);
    }

    /// Books a study room via [`LibraryRoomWriteClient::reserve_room`] and
    /// invalidates the corresponding read caches on success.
    pub async fn reserve_room_and_invalidate(
        &mut self,
        request: &LibraryRoomBookRequest,
    ) -> Result<LibraryRoomBookReceipt, Error> {
        let receipt = self.reserve_room(request).await?;
        self.invalidate_reservations_cache();
        Ok(receipt)
    }

    /// Cancels a study-room booking via
    /// [`LibraryRoomWriteClient::cancel_reservation`] and invalidates the
    /// corresponding read caches on success.
    pub async fn cancel_reservation_and_invalidate(
        &mut self,
        request: &LibraryRoomCancelRequest,
    ) -> Result<LibraryRoomCancelReceipt, Error> {
        let receipt = self.cancel_reservation(request).await?;
        self.invalidate_reservations_cache();
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier_ttls_match_domain_policy() {
        assert_eq!(cache_tiers::LONG_TTL.as_secs(), 12 * 60 * 60);
        assert_eq!(cache_tiers::MEDIUM_TTL.as_secs(), 30 * 60);
        assert_eq!(cache_tiers::SHORT_MEMORY_TTL.as_secs(), 90);
    }

    #[test]
    fn key_encoding_is_collision_free() {
        assert_eq!(encode_key_part("2026-04-12"), "2026-04-12");
        assert_eq!(encode_key_part("a:b=c/d"), "a%3Ab%3Dc%2Fd");
        assert_ne!(encode_key_part("a:b"), encode_key_part("a%3Ab"));
    }

    #[test]
    fn cache_miss_maps_to_error_code_cache_miss() {
        let err = map_cache_err(Service::Library, CacheReadError::CacheMiss);
        assert_eq!(err.service(), Service::Library);
        assert_eq!(err.code(), ErrorCode::CacheMiss);
    }
}
