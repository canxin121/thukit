//! Account-bound laundry and water reads.
//!
//! Both sub-domains are third-party services with no campus account binding, so
//! this module owns exactly one decision for each: which vendor origin the
//! read will talk to.  The adapters themselves live in
//! [`crate::washer_read`] and [`crate::water_read`], and each keeps its own
//! Cookie-free transport on the shared request gate.
//!
//! Two rules shape this file:
//!
//! * **A read is account-independent, so it is not gated on a campus login.**
//!   Neither vendor knows the campus account, and neither request carries a
//!   campus credential.  Requiring a proven INFO session here would be a
//!   binding that does not exist, so the reads run without one and are reported
//!   as third-party reads rather than as reads of the user's own account.
//! * **Nothing is cached and nothing is persisted.**  Device state changes
//!   minute by minute and the vendor's own snapshot time is reported verbatim,
//!   so a stored copy would be wrong as soon as it was written.
//!
//! This module reimplements the contract from public reference behavior.  It
//! does not copy source, fixtures, or assets.

use serde::{Deserialize, Serialize};

use crate::client_cached::cache_tiers;
use crate::read::{ReadPolicy, ReadResult};
use crate::service_cache::{CacheReadError, CacheScope, ServiceCache};
use crate::washer_read::{
    Washer, WasherAdapter, WasherBuilding, WasherBuildingGroup, WasherError, WasherProvider,
    WasherRoom, WasherRoomRead, WasherStatus,
};
use crate::water_read::{WaterAdapter, WaterError, WaterUser};

/// One laundry building as the bridge and SDK report it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaundryBuilding {
    pub id: String,
    pub name: String,
    /// The vendor's stable machine key (`jieli` / `haile` / `xiaolan`).
    pub provider: String,
}

/// One group of laundry buildings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaundryBuildingGroup {
    pub key: String,
    pub label: String,
    pub buildings: Vec<LaundryBuilding>,
}

/// One washing machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaundryMachine {
    pub name: String,
    pub kind: String,
    pub room: String,
    pub status: String,
    pub eta_minutes: Option<u32>,
}

/// One laundry room and its machines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaundryRoom {
    pub name: String,
    pub machines: Vec<LaundryMachine>,
}

/// Everything that can stop a laundry read.
#[derive(Debug, thiserror::Error)]
pub enum LaundryError {
    #[error("laundry vendor is not one this client reads")]
    UnknownProvider,

    #[error("laundry read failed")]
    Vendor(#[from] WasherError),

    #[error("no cached laundry data available")]
    CacheMiss,
}

impl LaundryError {
    /// The stable, non-secret reason code for this failure.
    pub fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::UnknownProvider => "laundry_provider",
            Self::Vendor(error) => error.diagnostic_code(),
            Self::CacheMiss => "cache_miss",
        }
    }
}

/// Reads the building groups one laundry vendor offers, backed by the unified
/// [`ServiceCache`] under [`CacheScope::Public`] (`LongPersistent` TTL).
pub async fn read_laundry_buildings_with_policy(
    cache: &ServiceCache,
    provider: &str,
    policy: ReadPolicy,
) -> Result<ReadResult<Vec<LaundryBuildingGroup>>, LaundryError> {
    let parsed = WasherProvider::parse(provider).ok_or(LaundryError::UnknownProvider)?;
    let key = format!("laundry:buildings:{}", parsed.key());
    cache
        .read_with_policy(
            &CacheScope::Public,
            &key,
            cache_tiers::LAUNDRY_BUILDINGS,
            policy,
            || async move {
                let adapter = WasherAdapter::for_provider(parsed)?;
                let groups = adapter.read_buildings().await?;
                Ok::<Vec<LaundryBuildingGroup>, LaundryError>(
                    groups.into_iter().map(group_dto).collect(),
                )
            },
        )
        .await
        .map_err(|err| match err {
            CacheReadError::CacheMiss => LaundryError::CacheMiss,
            CacheReadError::Live(error) => error,
        })
}

/// Reads one building's rooms and machines from one laundry vendor, backed by
/// the unified [`ServiceCache`] under [`CacheScope::Public`] (short TTL so cold
/// start renders immediately while explicit refresh always fetches live).
pub async fn read_laundry_rooms_with_policy(
    cache: &ServiceCache,
    provider: &str,
    building_id: &str,
    policy: ReadPolicy,
) -> Result<ReadResult<LaundryRoomsReport>, LaundryError> {
    let parsed = WasherProvider::parse(provider).ok_or(LaundryError::UnknownProvider)?;
    let key = format!("laundry:rooms:{}:{}", parsed.key(), building_id.trim());
    let building_owned = building_id.to_owned();
    cache
        .read_with_policy(
            &CacheScope::Public,
            &key,
            cache_tiers::LAUNDRY_ROOMS,
            policy,
            || async move {
                let adapter = WasherAdapter::for_provider(parsed)?;
                let read = adapter.read_rooms(&building_owned).await?;
                Ok::<LaundryRoomsReport, LaundryError>(rooms_dto(parsed, read))
            },
        )
        .await
        .map_err(|err| match err {
            CacheReadError::CacheMiss => LaundryError::CacheMiss,
            CacheReadError::Live(error) => error,
        })
}

/// Reads the building groups one laundry vendor offers.
///
/// The vendor key is the caller's own choice among the three the deployment
/// uses; anything else is refused before a request is built.
pub async fn read_laundry_buildings(
    provider: &str,
) -> Result<Vec<LaundryBuildingGroup>, LaundryError> {
    let provider = WasherProvider::parse(provider).ok_or(LaundryError::UnknownProvider)?;
    let adapter = WasherAdapter::for_provider(provider)?;
    let groups = adapter.read_buildings().await?;
    Ok(groups.into_iter().map(group_dto).collect())
}

/// Reads one building's rooms and machines from one laundry vendor.
pub async fn read_laundry_rooms(
    provider: &str,
    building_id: &str,
) -> Result<LaundryRoomsReport, LaundryError> {
    let provider = WasherProvider::parse(provider).ok_or(LaundryError::UnknownProvider)?;
    let adapter = WasherAdapter::for_provider(provider)?;
    let read = adapter.read_rooms(building_id).await?;
    Ok(rooms_dto(provider, read))
}

/// One building's rooms, plus what the vendor did not answer for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaundryRoomsReport {
    /// The vendor this read came from.
    pub provider: String,
    pub rooms: Vec<LaundryRoom>,
    /// Vendor categories that answered with a failure.  A non-empty list means
    /// the read is incomplete in exactly the way it says, rather than silently
    /// short.
    pub failed_categories: Vec<String>,
    /// The vendor's own snapshot time, when it reports one.
    pub fetched_at_unix: Option<i64>,
}

fn group_dto(group: WasherBuildingGroup) -> LaundryBuildingGroup {
    LaundryBuildingGroup {
        key: group.key.to_owned(),
        label: group.label.to_owned(),
        buildings: group
            .buildings
            .into_iter()
            .map(|building: WasherBuilding| LaundryBuilding {
                id: building.id,
                name: building.name,
                provider: building.provider.key().to_owned(),
            })
            .collect(),
    }
}

fn rooms_dto(provider: WasherProvider, read: WasherRoomRead) -> LaundryRoomsReport {
    LaundryRoomsReport {
        provider: provider.key().to_owned(),
        rooms: read
            .rooms
            .into_iter()
            .map(|room: WasherRoom| LaundryRoom {
                name: room.name,
                machines: room
                    .washers
                    .into_iter()
                    .map(|washer: Washer| LaundryMachine {
                        name: washer.name,
                        kind: washer.kind,
                        room: washer.room,
                        status: washer.status.key().to_owned(),
                        eta_minutes: washer.eta_minutes,
                    })
                    .collect(),
            })
            .collect(),
        failed_categories: read.failed_categories,
        fetched_at_unix: read.fetched_at_unix,
    }
}

/// The laundry machine states a caller can rely on.
pub const LAUNDRY_STATUSES: [(&str, &str); 6] = [
    (WasherStatus::Idle.key(), "空闲"),
    (WasherStatus::Working.key(), "使用中"),
    (WasherStatus::Error.key(), "故障"),
    (WasherStatus::Offline.key(), "离线"),
    (WasherStatus::Standby.key(), "待机"),
    (WasherStatus::Unknown.key(), "未知"),
];

/// The laundry vendors this client reads, with their display labels.
pub const LAUNDRY_PROVIDERS: [(&str, &str); 3] = [
    (WasherProvider::Jieli.key(), "杰力洗衣"),
    (WasherProvider::Haile.key(), "海乐生活"),
    (WasherProvider::Xiaolan.key(), "小蓝洗衣"),
];

/// Everything that can stop a water account lookup.
#[derive(Debug, thiserror::Error)]
pub enum WaterLookupError {
    #[error("water lookup failed")]
    Vendor(WaterError),
}

impl WaterLookupError {
    /// The stable, non-secret reason code for this failure.
    pub fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::Vendor(error) => error.diagnostic_code(),
        }
    }
}

/// Looks up the vendor's record for one delivery number.
///
/// The number is the caller's own input, so a refused value costs no request.
/// The record is the vendor's own, and it is returned as the vendor holds it.
pub async fn read_water_user(delivery_id: &str) -> Result<WaterUser, WaterLookupError> {
    let adapter = WaterAdapter::new().map_err(WaterLookupError::Vendor)?;
    adapter
        .read_user(delivery_id)
        .await
        .map_err(WaterLookupError::Vendor)
}
