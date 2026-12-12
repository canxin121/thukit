//! Flutter/App bridge DTOs and read-only endpoints for the newly added
//! Tsinghua campus services (Hall, Career, Library Traffic, Shuimu Discover,
//! Cloud server info, Campus Bus, and RFC 5545 `.ics` calendar export).

use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::transport::CampusHttpTransport;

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
pub struct CareerTalkDto {
    pub title: String,
    pub date: String,
    pub time: String,
    pub location: String,
    pub detail_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTrafficDto {
    pub in_library_count: u32,
    pub used_seats: u32,
    pub total_seats: u32,
    pub available_seats: u32,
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
pub struct CloudServerInfoDto {
    pub version: String,
    pub features: Vec<String>,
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
pub struct LearnIcsEventInputDto {
    pub uid: String,
    pub summary: String,
    pub start_iso: String,
    pub end_iso: Option<String>,
    pub location: Option<String>,
    pub description: Option<String>,
    pub reminder_minutes_before: Option<u32>,
}

/// Loads recent events from New Tsinghua Hall (`www.hall.tsinghua.edu.cn`).
pub async fn fetch_hall_events(page: u32) -> Result<Vec<HallEventDto>, String> {
    let adapter = crate::hall_read::HallAdapter::new(extra_transport()?);
    let result = adapter
        .list_events_page(page.max(1))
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
        .collect())
}

/// Loads career talks for `date_yyyymmdd` (e.g. `"20261212"`) from `career.cic.tsinghua.edu.cn`.
pub async fn fetch_career_talks(date_yyyymmdd: String) -> Result<Vec<CareerTalkDto>, String> {
    let adapter = crate::career_read::CareerAdapter::new(extra_transport()?);
    let talks = adapter
        .list_talks_by_date(date_yyyymmdd.trim())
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
        .collect())
}

/// Loads real-time Tsinghua Library occupancy from `lib.tsinghua.edu.cn`.
pub async fn fetch_library_traffic() -> Result<LibraryTrafficDto, String> {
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
}

/// Loads available search scopes from Shuimu Discover (`discover.lib.tsinghua.edu.cn`).
pub async fn fetch_discover_lib_scopes() -> Result<Vec<DiscoverScopeDto>, String> {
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
        .collect())
}

/// Searches the Shuimu Discover catalog (`discover.lib.tsinghua.edu.cn`).
pub async fn search_discover_lib(
    query: String,
    scope: String,
    page: u32,
    page_size: u32,
) -> Result<Vec<DiscoverSearchHitDto>, String> {
    let adapter = crate::discover_lib_read::DiscoverLibAdapter::with_transport(
        extra_transport()?,
        crate::discover_lib_read::DISCOVER_LIB_BASE_URL,
    )
    .map_err(|e| format!("discover_lib_config_failed: {e}"))?;
    let size = page_size.clamp(1, 50);
    let opts = crate::discover_lib_read::DiscoverSearchOptions {
        scope: if scope.trim().is_empty() {
            "default_scope".to_owned()
        } else {
            scope
        },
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
        .collect())
}

/// Loads public server info from Tsinghua Cloud (`cloud.tsinghua.edu.cn`).
pub async fn fetch_cloud_server_info() -> Result<CloudServerInfoDto, String> {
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
}

/// Loads live campus shuttle timetable and surrounding transit info (`www.tsinghua.edu.cn`).
pub async fn fetch_campus_bus_info() -> Result<CampusBusInfoDto, String> {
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
