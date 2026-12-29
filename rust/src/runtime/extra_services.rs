//! Flutter/App bridge DTOs and read-only endpoints for the newly added
//! Tsinghua campus services (Hall, Career, Library Traffic, Shuimu Discover,
//! Cloud server info, Campus Bus, and RFC 5545 `.ics` calendar export),
//! backed by the unified two-tier [`ServiceCache`] for instant cache-first UI
//! rendering plus explicit live refresh.

use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{OnceLock, RwLock},
    time::Duration,
};

use crate::{
    client_cached::cache_tiers,
    read::{CacheFreshness, ReadPolicy, ReadSource},
    service_cache::{CacheReadError, CacheScope, CacheTier, ServiceCache},
    transport::CampusHttpTransport,
};

static EXTRA_CACHE: OnceLock<RwLock<ServiceCache>> = OnceLock::new();

fn extra_cache() -> ServiceCache {
    let lock = EXTRA_CACHE.get_or_init(|| RwLock::new(ServiceCache::memory_only()));
    lock.read().expect("extra cache lock").clone()
}

/// Binds the extra-services cache to an existing [`ServiceCache`] instance so
/// extra endpoints share the exact same L1 memory and L2 disk cache as `Client`.
pub fn bind_extra_cache(cache: ServiceCache) {
    let lock = EXTRA_CACHE.get_or_init(|| RwLock::new(ServiceCache::memory_only()));
    if let Ok(mut guard) = lock.write() {
        *guard = cache;
    }
}

/// Configures a persistent directory for the Flutter extra-services cache so
/// cached campus data survives app restarts.
pub fn configure_extra_cache_dir(dir: String) {
    let trimmed = dir.trim();
    if trimmed.is_empty() {
        return;
    }
    bind_extra_cache(ServiceCache::with_directory(PathBuf::from(trimmed)));
}

/// Clears all cached entries in the extra-services cache.
pub fn clear_extra_service_cache() {
    extra_cache().clear_all();
}

/// Unified 3-mode read policy for Flutter SWR ("show cache first, then refresh").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtraReadPolicy {
    /// Return cached data immediately (0 network requests); returns `None`/error on miss.
    CacheOnly,
    /// Return fresh cache if within TTL, otherwise fetch live and update cache.
    PreferFreshCache,
    /// Always fetch live and overwrite cache; existing cache is untouched on error.
    Refresh,
}

impl From<ExtraReadPolicy> for ReadPolicy {
    fn from(value: ExtraReadPolicy) -> Self {
        match value {
            ExtraReadPolicy::CacheOnly => ReadPolicy::CacheOnly,
            ExtraReadPolicy::PreferFreshCache => ReadPolicy::PreferFreshCache,
            ExtraReadPolicy::Refresh => ReadPolicy::Refresh,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraCacheMetaDto {
    /// `"live"`, `"memory_cache"`, or `"persistent_cache"`.
    pub source: String,
    pub is_stale: bool,
    pub observed_at: String,
}

fn map_meta(meta: &crate::read::ReadMetadata) -> ExtraCacheMetaDto {
    let source = match meta.source() {
        ReadSource::Live => "live",
        ReadSource::MemoryCache => "memory_cache",
        ReadSource::ClientCache | ReadSource::PersistentCache => "persistent_cache",
    }
    .to_owned();
    ExtraCacheMetaDto {
        source,
        is_stale: matches!(meta.freshness(), CacheFreshness::Stale),
        observed_at: meta.observed_at().to_rfc3339(),
    }
}

fn extra_transport() -> Result<CampusHttpTransport, String> {
    CampusHttpTransport::with_timeout("THUdo/extra-services", Duration::from_secs(15))
        .map_err(|e| format!("transport_init_failed: {e}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallEventDto {
    pub id: String,
    pub title: String,
    pub category: String,
    pub venue: String,
    pub show_time: String,
    pub price_info: String,
    pub detail_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallEventsResponseDto {
    pub items: Vec<HallEventDto>,
    pub meta: ExtraCacheMetaDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerTalkDto {
    pub title: String,
    pub date: String,
    pub time: String,
    pub location: String,
    pub detail_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerTalksResponseDto {
    pub items: Vec<CareerTalkDto>,
    pub meta: ExtraCacheMetaDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTrafficDto {
    pub in_library_count: u32,
    pub used_seats: u32,
    pub total_seats: u32,
    pub available_seats: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTrafficResponseDto {
    pub data: LibraryTrafficDto,
    pub meta: ExtraCacheMetaDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverScopeDto {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverSearchHitDto {
    pub record_id: String,
    pub title: String,
    pub author: String,
    pub publisher: String,
    pub year: String,
    pub material_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverSearchResponseDto {
    pub items: Vec<DiscoverSearchHitDto>,
    pub meta: ExtraCacheMetaDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudServerInfoDto {
    pub version: String,
    pub features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudServerInfoResponseDto {
    pub data: CloudServerInfoDto,
    pub meta: ExtraCacheMetaDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusBusRouteDto {
    pub name: String,
    pub departure: String,
    pub schedule_summary: String,
    pub stops: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusBusInfoDto {
    pub weekday_hours: String,
    pub weekend_hours: String,
    pub routes: Vec<CampusBusRouteDto>,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusBusResponseDto {
    pub data: CampusBusInfoDto,
    pub meta: ExtraCacheMetaDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnIcsEventInputDto {
    pub uid: String,
    pub summary: String,
    pub start_iso: String,
    pub end_iso: Option<String>,
    pub location: Option<String>,
    pub description: Option<String>,
    pub reminder_minutes_before: Option<u32>,
}

const EXTRA_DTO_KEY_PREFIX: &str = "extra_dto:";

async fn read_cached_or_live<T, F, Fut>(
    key: &str,
    tier: CacheTier,
    policy: ExtraReadPolicy,
    fetch: F,
) -> Result<Option<(T, ExtraCacheMetaDto)>, String>
where
    T: Serialize + serde::de::DeserializeOwned + Clone,
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let namespaced_key = if key.starts_with(EXTRA_DTO_KEY_PREFIX) {
        key.to_owned()
    } else {
        format!("{EXTRA_DTO_KEY_PREFIX}{key}")
    };
    match extra_cache()
        .read_with_policy(
            &CacheScope::Public,
            &namespaced_key,
            tier,
            policy.into(),
            fetch,
        )
        .await
    {
        Ok(res) => {
            let meta = map_meta(res.metadata());
            let (data, _) = res.into_parts();
            Ok(Some((data, meta)))
        }
        Err(CacheReadError::CacheMiss) => Ok(None),
        Err(CacheReadError::Live(e)) => Err(e),
    }
}

/// Loads recent events from New Tsinghua Hall with explicit cache/refresh policy.
/// Returns `Ok(None)` only when `policy == ExtraReadPolicy::CacheOnly` and no cache exists.
pub async fn fetch_hall_events_with_policy(
    page: u32,
    policy: ExtraReadPolicy,
) -> Result<Option<HallEventsResponseDto>, String> {
    let page = page.max(1);
    let key = format!("hall:events:p{page}");
    let out = read_cached_or_live(&key, cache_tiers::HALL, policy, || async move {
        let adapter = crate::hall_read::HallAdapter::new(extra_transport()?);
        let result = adapter
            .list_events_page(page)
            .await
            .map_err(|e| format!("hall_events_failed: {e}"))?;
        Ok(result
            .events
            .into_iter()
            .map(|ev| HallEventDto {
                id: ev.id.to_string(),
                title: ev.title,
                category: ev.category,
                venue: ev.venue,
                show_time: ev.show_time,
                price_info: ev.ticket_price.unwrap_or_default(),
                detail_url: ev.detail_url,
            })
            .collect::<Vec<_>>())
    })
    .await?;
    Ok(out.map(|(items, meta)| HallEventsResponseDto { items, meta }))
}

/// Convenience wrapper (default `PreferFreshCache`).
pub async fn fetch_hall_events(page: u32) -> Result<Vec<HallEventDto>, String> {
    Ok(fetch_hall_events_with_policy(page, ExtraReadPolicy::PreferFreshCache)
        .await?
        .map(|r| r.items)
        .unwrap_or_default())
}

/// Loads career talks for `date_yyyymmdd` with explicit cache/refresh policy.
pub async fn fetch_career_talks_with_policy(
    date_yyyymmdd: String,
    policy: ExtraReadPolicy,
) -> Result<Option<CareerTalksResponseDto>, String> {
    let date = date_yyyymmdd.trim().to_owned();
    let key = format!("career:talks:{date}");
    let out = read_cached_or_live(&key, cache_tiers::CAREER, policy, || async move {
        let adapter = crate::career_read::CareerAdapter::new(extra_transport()?);
        let talks = adapter
            .list_talks_by_date(&date)
            .await
            .map_err(|e| format!("career_talks_failed: {e}"))?;
        Ok(talks
            .into_iter()
            .map(|t| CareerTalkDto {
                title: t.title,
                date: t.date,
                time: t
                    .time_slot
                    .or_else(|| match (t.start_time, t.end_time) {
                        (Some(s), Some(e)) => Some(format!("{s}-{e}")),
                        (Some(s), None) => Some(s),
                        _ => None,
                    })
                    .unwrap_or_default(),
                location: t.venue.unwrap_or_default(),
                detail_url: t.detail_url.unwrap_or_default(),
            })
            .collect::<Vec<_>>())
    })
    .await?;
    Ok(out.map(|(items, meta)| CareerTalksResponseDto { items, meta }))
}

/// Convenience wrapper (default `PreferFreshCache`).
pub async fn fetch_career_talks(date_yyyymmdd: String) -> Result<Vec<CareerTalkDto>, String> {
    Ok(
        fetch_career_talks_with_policy(date_yyyymmdd, ExtraReadPolicy::PreferFreshCache)
            .await?
            .map(|r| r.items)
            .unwrap_or_default(),
    )
}

/// Loads real-time Tsinghua Library occupancy (short memory-only cache, never persisted to disk).
pub async fn fetch_library_traffic_with_policy(
    policy: ExtraReadPolicy,
) -> Result<Option<LibraryTrafficResponseDto>, String> {
    let out = read_cached_or_live(
        "extra_dto:library_traffic:snapshot",
        cache_tiers::LIBRARY_TRAFFIC,
        policy,
        || async move {
            let adapter = crate::library_traffic_read::LibraryTrafficAdapter::new(extra_transport()?);
            let snap = adapter
                .fetch_occupancy_snapshot()
                .await
                .map_err(|e| format!("library_traffic_failed: {e}"))?;
            Ok(LibraryTrafficDto {
                in_library_count: snap.in_library_count,
                used_seats: snap.used_seats,
                total_seats: snap.total_seats,
                available_seats: snap.available_seats,
            })
        },
    )
    .await?;
    Ok(out.map(|(data, meta)| LibraryTrafficResponseDto { data, meta }))
}

/// Convenience wrapper (default `PreferFreshCache`).
pub async fn fetch_library_traffic() -> Result<LibraryTrafficDto, String> {
    fetch_library_traffic_with_policy(ExtraReadPolicy::PreferFreshCache)
        .await?
        .map(|r| r.data)
        .ok_or_else(|| "library_traffic_cache_miss".to_owned())
}

/// Loads available search scopes from Shuimu Discover (long persistent cache).
pub async fn fetch_discover_lib_scopes() -> Result<Vec<DiscoverScopeDto>, String> {
    let out = read_cached_or_live(
        "extra_dto:discover_lib:scopes",
        cache_tiers::DISCOVER_LIB_SCOPES,
        ExtraReadPolicy::PreferFreshCache,
        || async move {
            let adapter = crate::discover_lib_read::DiscoverLibAdapter::with_transport(
                extra_transport()?,
                crate::discover_lib_read::DISCOVER_LIB_BASE_URL,
            )
            .map_err(|e| format!("discover_lib_config_failed: {e}"))?;
            let scopes = adapter
                .list_scopes()
                .await
                .map_err(|e| format!("discover_lib_scopes_failed: {e}"))?;
            Ok(scopes
                .into_iter()
                .map(|s| DiscoverScopeDto {
                    code: s.scope_id,
                    name: s.tab,
                })
                .collect::<Vec<_>>())
        },
    )
    .await?;
    Ok(out.map(|(items, _)| items).unwrap_or_default())
}

/// Searches the Shuimu Discover catalog with explicit cache/refresh policy.
pub async fn search_discover_lib_with_policy(
    query: String,
    scope: String,
    page: u32,
    page_size: u32,
    policy: ExtraReadPolicy,
) -> Result<Option<DiscoverSearchResponseDto>, String> {
    let size = page_size.clamp(1, 50);
    let eff_scope = if scope.trim().is_empty() {
        "default_scope".to_owned()
    } else {
        scope.trim().to_owned()
    };
    let key = format!(
        "extra_dto:discover_lib:search:{}:{}:{}:{}",
        eff_scope,
        page.max(1),
        size,
        query.trim().replace(':', "_")
    );
    let out = read_cached_or_live(
        &key,
        cache_tiers::DISCOVER_LIB_SEARCH,
        policy,
        || async move {
            let adapter = crate::discover_lib_read::DiscoverLibAdapter::with_transport(
                extra_transport()?,
                crate::discover_lib_read::DISCOVER_LIB_BASE_URL,
            )
            .map_err(|e| format!("discover_lib_config_failed: {e}"))?;
            let opts = crate::discover_lib_read::DiscoverSearchOptions {
                scope: eff_scope,
                offset: page.saturating_sub(1).saturating_mul(size),
                page_size: size,
                ..Default::default()
            };
            let res = adapter
                .search_catalog(&query, &opts)
                .await
                .map_err(|e| format!("discover_lib_search_failed: {e}"))?;
            Ok(res
                .hits
                .into_iter()
                .map(|it| DiscoverSearchHitDto {
                    record_id: it.record_id,
                    title: it.title,
                    author: it.creators.join(", "),
                    publisher: it.publisher.unwrap_or_default(),
                    year: it.creation_date.unwrap_or_default(),
                    material_type: it.resource_type.unwrap_or_default(),
                })
                .collect::<Vec<_>>())
        },
    )
    .await?;
    Ok(out.map(|(items, meta)| DiscoverSearchResponseDto { items, meta }))
}

/// Convenience wrapper (default `PreferFreshCache`).
pub async fn search_discover_lib(
    query: String,
    scope: String,
    page: u32,
    page_size: u32,
) -> Result<Vec<DiscoverSearchHitDto>, String> {
    Ok(
        search_discover_lib_with_policy(
            query,
            scope,
            page,
            page_size,
            ExtraReadPolicy::PreferFreshCache,
        )
        .await?
        .map(|r| r.items)
        .unwrap_or_default(),
    )
}

/// Loads public server info from Tsinghua Cloud with explicit cache/refresh policy.
pub async fn fetch_cloud_server_info_with_policy(
    policy: ExtraReadPolicy,
) -> Result<Option<CloudServerInfoResponseDto>, String> {
    let out = read_cached_or_live(
        "extra_dto:cloud:server_info",
        cache_tiers::CLOUD,
        policy,
        || async move {
            let adapter = crate::cloud_read::CloudAdapter::with_transport(
                extra_transport()?,
                crate::cloud_read::CLOUD_BASE_URL,
                crate::cloud_read::CloudAuth::Anonymous,
            )
            .map_err(|e| format!("cloud_config_failed: {e}"))?;
            let info = adapter
                .server_info()
                .await
                .map_err(|e| format!("cloud_server_info_failed: {e}"))?;
            Ok(CloudServerInfoDto {
                version: info.version,
                features: info.features,
            })
        },
    )
    .await?;
    Ok(out.map(|(data, meta)| CloudServerInfoResponseDto { data, meta }))
}

/// Convenience wrapper (default `PreferFreshCache`).
pub async fn fetch_cloud_server_info() -> Result<CloudServerInfoDto, String> {
    fetch_cloud_server_info_with_policy(ExtraReadPolicy::PreferFreshCache)
        .await?
        .map(|r| r.data)
        .ok_or_else(|| "cloud_server_info_cache_miss".to_owned())
}

/// Loads live campus shuttle timetable and surrounding transit info with explicit cache/refresh policy.
pub async fn fetch_campus_bus_info_with_policy(
    policy: ExtraReadPolicy,
) -> Result<Option<CampusBusResponseDto>, String> {
    let out = read_cached_or_live(
        "extra_dto:campus_bus:info",
        cache_tiers::CAMPUS_BUS,
        policy,
        || async move {
            let adapter = crate::campus_bus_read::CampusBusAdapter::new()
                .map_err(|e| format!("campus_bus_config_failed: {e}"))?;
            let snap = adapter
                .fetch_live_info()
                .await
                .map_err(|e| format!("campus_bus_failed: {e}"))?;
            Ok(CampusBusInfoDto {
                weekday_hours: snap
                    .operating_hours
                    .as_ref()
                    .map(|h| h.weekday.clone())
                    .unwrap_or_default(),
                weekend_hours: snap
                    .operating_hours
                    .as_ref()
                    .map(|h| h.weekend_holiday.clone())
                    .unwrap_or_default(),
                routes: snap
                    .routes
                    .into_iter()
                    .map(|r| CampusBusRouteDto {
                        name: r.name,
                        departure: r.departure_hub.unwrap_or_default(),
                        schedule_summary: r.operating_hours.or(r.notes).unwrap_or_default(),
                        stops: r.stops.into_iter().map(|s| s.name).collect(),
                    })
                    .collect(),
                notices: snap
                    .notices
                    .into_iter()
                    .map(|n| format!("{}: {}", n.title, n.body))
                    .collect(),
            })
        },
    )
    .await?;
    Ok(out.map(|(data, meta)| CampusBusResponseDto { data, meta }))
}

/// Convenience wrapper (default `PreferFreshCache`).
pub async fn fetch_campus_bus_info() -> Result<CampusBusInfoDto, String> {
    fetch_campus_bus_info_with_policy(ExtraReadPolicy::PreferFreshCache)
        .await?
        .map(|r| r.data)
        .ok_or_else(|| "campus_bus_cache_miss".to_owned())
}

/// Exports structured events to an RFC 5545 `.ics` calendar string.
pub fn build_learn_ics_calendar(
    calendar_name: String,
    events: Vec<LearnIcsEventInputDto>,
) -> Result<String, String> {
    let mut cal = crate::learn_ics::IcsCalendar::new().with_name(calendar_name);
    for ev in events {
        let start = chrono::DateTime::parse_from_rfc3339(&ev.start_iso)
            .map(|dt| crate::learn_ics::IcsDateTime::Utc(dt.with_timezone(&chrono::Utc)))
            .map_err(|e| format!("invalid_start_iso: {e}"))?;
        let mut builder = crate::learn_ics::IcsEvent::builder(ev.uid, ev.summary, start);
        if let Some(end_iso) = ev.end_iso {
            let end = chrono::DateTime::parse_from_rfc3339(&end_iso)
                .map(|dt| crate::learn_ics::IcsDateTime::Utc(dt.with_timezone(&chrono::Utc)))
                .map_err(|e| format!("invalid_end_iso: {e}"))?;
            builder = builder.dtend(end);
        }
        if let Some(loc) = ev.location {
            builder = builder.location(loc);
        }
        if let Some(desc) = ev.description {
            builder = builder.description(desc);
        }
        if let Some(mins) = ev.reminder_minutes_before {
            let alarm = crate::learn_ics::IcsAlarm::display(mins, "THUdo 提醒")
                .map_err(|e| format!("ics_alarm_failed: {e}"))?;
            builder = builder.alarm(alarm);
        }
        let built = builder.build().map_err(|e| format!("ics_build_failed: {e}"))?;
        cal.add_event(built);
    }
    Ok(cal.to_ics_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_read::CloudServerInfo;
    use crate::discover_lib_read::DiscoverScope;
    use uuid::Uuid;

    #[tokio::test]
    async fn extra_dto_keys_do_not_collide_with_client_service_cache_keys() {
        let dir = std::env::temp_dir().join(format!("thukit_extra_cache_ns_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let client_cache = ServiceCache::with_directory(dir.clone());
        let client_scopes = vec![DiscoverScope {
            scope_id: "default_scope".to_owned(),
            tab: "All".to_owned(),
            label: None,
            types: String::new(),
            locations: String::new(),
        }];
        let client_cloud = CloudServerInfo {
            version: "11.0.0".to_owned(),
            features: vec!["seafile-basic".to_owned()],
            encrypted_library_version: None,
        };
        client_cache.write_cached(
            &CacheScope::Public,
            "discover_lib:scopes",
            cache_tiers::DISCOVER_LIB_SCOPES,
            &client_scopes,
        );
        client_cache.write_cached(
            &CacheScope::Public,
            "cloud:server_info",
            cache_tiers::CLOUD,
            &client_cloud,
        );

        // Write DTO values into the same directory via extra_services' namespaced keys.
        let extra = ServiceCache::with_directory(dir.clone());
        let dto_scopes = vec![DiscoverScopeDto {
            code: "books".to_owned(),
            name: "Books".to_owned(),
        }];
        let dto_cloud = CloudServerInfoDto {
            version: "12.0.0".to_owned(),
            features: vec!["dto-feature".to_owned()],
        };
        extra.write_cached(
            &CacheScope::Public,
            "extra_dto:discover_lib:scopes",
            cache_tiers::DISCOVER_LIB_SCOPES,
            &dto_scopes,
        );
        extra.write_cached(
            &CacheScope::Public,
            "extra_dto:cloud:server_info",
            cache_tiers::CLOUD,
            &dto_cloud,
        );

        // Cold reads of both schemas from the shared directory must succeed cleanly.
        let cold = ServiceCache::with_directory(dir.clone());
        assert_eq!(
            cold.read_cached::<Vec<DiscoverScope>>(
                &CacheScope::Public,
                "discover_lib:scopes",
                cache_tiers::DISCOVER_LIB_SCOPES,
            )
            .expect("client discover scopes intact")
            .data(),
            &client_scopes
        );
        assert_eq!(
            cold.read_cached::<Vec<DiscoverScopeDto>>(
                &CacheScope::Public,
                "extra_dto:discover_lib:scopes",
                cache_tiers::DISCOVER_LIB_SCOPES,
            )
            .expect("extra dto discover scopes intact")
            .data(),
            &dto_scopes
        );
        assert_eq!(
            cold.read_cached::<CloudServerInfo>(
                &CacheScope::Public,
                "cloud:server_info",
                cache_tiers::CLOUD,
            )
            .expect("client cloud server info intact")
            .data(),
            &client_cloud
        );
        assert_eq!(
            cold.read_cached::<CloudServerInfoDto>(
                &CacheScope::Public,
                "extra_dto:cloud:server_info",
                cache_tiers::CLOUD,
            )
            .expect("extra dto cloud server info intact")
            .data(),
            &dto_cloud
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
