//! Read-only adapter for Tsinghua University Library real-time occupancy and
//! seat availability (`https://lib.tsinghua.edu.cn/` and
//! `https://seat.lib.tsinghua.edu.cn/`).
//!
//! Verified live public endpoints:
//! - `POST https://lib.tsinghua.edu.cn/system/resource/app/getLibNum.jsp`
//!   — returns JSON array `[{"num": <used_seats>, "sum": <total_seats>}]`
//!   displayed in the homepage header (`已使用座位量 / 座位总量`).
//! - `POST https://lib.tsinghua.edu.cn/system/resource/app/getLibraryInside.jsp`
//!   — returns plain-text integer `<in_library_count>` (`馆内人数`).
//! - `GET https://seat.lib.tsinghua.edu.cn/home/web/f_second`
//!   — returns per-building real-time seat availability cards
//!   (`今日剩余<available>，总量<total>`) across library branches
//!   (北馆(李文正馆), 西馆(逸夫馆), 文科图书馆, 法律图书馆, 美术图书馆, 金融图书馆).

use chrono::{DateTime, Utc};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for the Tsinghua Library homepage endpoints.
pub const DEFAULT_LIB_BASE_URL: &str = "https://lib.tsinghua.edu.cn";

/// Default origin for the Tsinghua Library seat reservation overview.
pub const DEFAULT_SEAT_BASE_URL: &str = "https://seat.lib.tsinghua.edu.cn";

/// Endpoint returning `[{"num": <used>, "sum": <total>}]`.
pub const LIB_SEAT_NUM_PATH: &str = "/system/resource/app/getLibNum.jsp";

/// Endpoint returning the plain-text current in-library headcount.
pub const LIB_INSIDE_COUNT_PATH: &str = "/system/resource/app/getLibraryInside.jsp";

/// Seat system overview page listing remaining and total seats per building.
pub const SEAT_OVERVIEW_PATH: &str = "/home/web/f_second";

/// Real-time seat availability for one library building/branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryBuildingSeats {
    pub area_id: Option<u32>,
    pub building_name: String,
    pub available_seats: u32,
    pub total_seats: u32,
    pub occupied_seats: u32,
    pub booking_url: Option<String>,
}

/// Real-time snapshot of Tsinghua Library occupancy and seat availability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryOccupancySnapshot {
    /// Current headcount inside the library (`getLibraryInside.jsp`).
    pub in_library_count: u32,
    /// Currently used seats across the main library summary (`getLibNum.jsp` `num`).
    pub used_seats: u32,
    /// Total seats in the main library summary (`getLibNum.jsp` `sum`).
    pub total_seats: u32,
    /// Derived available seats (`total_seats.saturating_sub(used_seats)`).
    pub available_seats: u32,
    /// Today's cumulative entry count when published by the library portal.
    /// Currently `lib.tsinghua.edu.cn` renders `-` for `.peopleNum` without an
    /// active API endpoint, so this field is `None` unless populated.
    pub today_entry_count: Option<u32>,
    /// Per-building real-time seat breakdown from `seat.lib.tsinghua.edu.cn`.
    pub buildings: Vec<LibraryBuildingSeats>,
    /// UTC timestamp when this snapshot was assembled.
    pub fetched_at: DateTime<Utc>,
}

/// Errors produced by [`LibraryTrafficAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum LibraryTrafficError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode library traffic JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("failed to parse library traffic response: {0}")]
    Parse(String),
}

/// Read-only adapter for Tsinghua Library real-time occupancy and seat counts.
#[derive(Clone)]
pub struct LibraryTrafficAdapter {
    transport: CampusHttpTransport,
    lib_base_url: String,
    seat_base_url: String,
}

impl LibraryTrafficAdapter {
    /// Creates an adapter targeting `https://lib.tsinghua.edu.cn` and
    /// `https://seat.lib.tsinghua.edu.cn`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_urls(transport, DEFAULT_LIB_BASE_URL, DEFAULT_SEAT_BASE_URL)
    }

    /// Creates an adapter targeting custom base URLs (useful for testing).
    pub fn with_base_urls(
        transport: CampusHttpTransport,
        lib_base_url: impl Into<String>,
        seat_base_url: impl Into<String>,
    ) -> Self {
        Self {
            transport,
            lib_base_url: lib_base_url.into().trim_end_matches('/').to_owned(),
            seat_base_url: seat_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Fetches `(used_seats, total_seats)` from `POST /system/resource/app/getLibNum.jsp`.
    pub async fn fetch_seat_summary(&self) -> Result<(u32, u32), LibraryTrafficError> {
        let endpoint = format!("{}{}", self.lib_base_url, LIB_SEAT_NUM_PATH);
        let body = self.transport.post_form_encoded(&endpoint, "").await?;
        parse_lib_seat_num_json(&body)
    }

    /// Fetches current in-library headcount from `POST /system/resource/app/getLibraryInside.jsp`.
    pub async fn fetch_in_library_count(&self) -> Result<u32, LibraryTrafficError> {
        let endpoint = format!("{}{}", self.lib_base_url, LIB_INSIDE_COUNT_PATH);
        let body = self.transport.post_form_encoded(&endpoint, "").await?;
        parse_lib_inside_count(&body)
    }

    /// Fetches per-building seat counts from `GET /home/web/f_second`.
    pub async fn fetch_building_seats(
        &self,
    ) -> Result<Vec<LibraryBuildingSeats>, LibraryTrafficError> {
        let endpoint = format!("{}{}", self.seat_base_url, SEAT_OVERVIEW_PATH);
        let html = self.transport.get_text(&endpoint).await?;
        parse_seat_buildings_html(&html, &self.seat_base_url)
    }

    /// Fetches a complete real-time [`LibraryOccupancySnapshot`] across both
    /// `lib.tsinghua.edu.cn` and `seat.lib.tsinghua.edu.cn`.
    pub async fn fetch_occupancy_snapshot(
        &self,
    ) -> Result<LibraryOccupancySnapshot, LibraryTrafficError> {
        let (seat_res, inside_res, buildings_res) = tokio::join!(
            self.fetch_seat_summary(),
            self.fetch_in_library_count(),
            self.fetch_building_seats(),
        );
        let buildings = buildings_res.unwrap_or_default();
        let (used_seats, total_seats) = match seat_res {
            Ok(pair) => pair,
            Err(err) => {
                if inside_res.is_err() && buildings.is_empty() {
                    return Err(err);
                }
                let total: u32 = buildings.iter().map(|b| b.total_seats).sum();
                let used: u32 = buildings.iter().map(|b| b.occupied_seats).sum();
                (used, total)
            }
        };
        let in_library_count = match inside_res {
            Ok(count) => count,
            Err(_) => 0,
        };
        Ok(LibraryOccupancySnapshot {
            in_library_count,
            used_seats,
            total_seats,
            available_seats: total_seats.saturating_sub(used_seats),
            today_entry_count: None,
            buildings,
            fetched_at: Utc::now(),
        })
    }
}

#[derive(Debug, Deserialize)]
struct RawLibSeatNum {
    num: u32,
    sum: u32,
}

/// Parses the JSON array returned by `/system/resource/app/getLibNum.jsp`.
///
/// Returns `(used_seats, total_seats)`.
pub fn parse_lib_seat_num_json(body: &str) -> Result<(u32, u32), LibraryTrafficError> {
    let items: Vec<RawLibSeatNum> = serde_json::from_str(body.trim())?;
    let first = items.into_iter().next().ok_or_else(|| {
        LibraryTrafficError::Parse("getLibNum.jsp returned an empty JSON array".to_owned())
    })?;
    Ok((first.num, first.sum))
}

/// Parses the plain-text integer returned by `/system/resource/app/getLibraryInside.jsp`.
pub fn parse_lib_inside_count(body: &str) -> Result<u32, LibraryTrafficError> {
    let trimmed = body.trim();
    trimmed.parse::<u32>().map_err(|_| {
        LibraryTrafficError::Parse(format!(
            "unexpected non-integer getLibraryInside.jsp body: {trimmed:?}"
        ))
    })
}

/// Parses per-building real-time seat cards from `seat.lib.tsinghua.edu.cn/home/web/f_second`.
pub fn parse_seat_buildings_html(
    html: &str,
    seat_base_url: &str,
) -> Result<Vec<LibraryBuildingSeats>, LibraryTrafficError> {
    let document = Html::parse_document(html);
    let origin = seat_base_url.trim_end_matches('/');

    let room_sel = Selector::parse("div.rooms").expect("static selector");
    let text_sel = Selector::parse("div.ceng.nowap.zh").expect("static selector");
    let seat_link_sel = Selector::parse("div.seat a[href]").expect("static selector");

    let mut buildings = Vec::new();
    for room in document.select(&room_sel) {
        let mut lines = room
            .select(&text_sel)
            .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty());

        let Some(building_name) = lines.next() else {
            continue;
        };
        let Some(count_line) = lines.next() else {
            continue;
        };
        let Some((available_seats, total_seats)) = parse_remaining_and_total(&count_line) else {
            continue;
        };
        let href = room
            .select(&seat_link_sel)
            .next()
            .and_then(|a| a.value().attr("href"))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let area_id = href.and_then(extract_area_id);
        let booking_url = href.map(|path| resolve_url(origin, path));

        buildings.push(LibraryBuildingSeats {
            area_id,
            building_name,
            available_seats,
            total_seats,
            occupied_seats: total_seats.saturating_sub(available_seats),
            booking_url,
        });
    }

    if buildings.is_empty() {
        return Err(LibraryTrafficError::Parse(
            "no building seat cards found in seat overview HTML".to_owned(),
        ));
    }
    Ok(buildings)
}

fn parse_remaining_and_total(line: &str) -> Option<(u32, u32)> {
    let after_rem = line.split("今日剩余").nth(1)?;
    let rem_digits: String = after_rem
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    let after_total = line.split("总量").nth(1)?;
    let total_digits: String = after_total
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    let available = rem_digits.parse::<u32>().ok()?;
    let total = total_digits.parse::<u32>().ok()?;
    Some((available, total))
}

fn extract_area_id(href: &str) -> Option<u32> {
    let trimmed = href.split('?').next()?.trim_end_matches('/');
    trimmed.rsplit('/').next()?.parse::<u32>().ok()
}

fn resolve_url(origin: &str, path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        path.to_owned()
    } else if path.starts_with('/') {
        format!("{origin}{path}")
    } else {
        format!("{origin}/{path}")
    }
}

fn normalize_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SEAT_OVERVIEW_HTML: &str = r#"
    <div class="col-xs-12 col-md-4">
        <div class="rooms">
            <div class="ceng nowap zh"><b>北馆(李文正馆)</b></div>
            <div class="ceng nowap zh"><b>今日剩余450，总量878</b></div>
            <div class="seat"><a href="/home/web/seat/area/35">座 位</a></div>
        </div>
    </div>
    <div class="col-xs-12 col-md-4">
        <div class="rooms">
            <div class="ceng nowap zh"><b>西馆(逸夫馆)</b></div>
            <div class="ceng nowap zh"><b>今日剩余586，总量876</b></div>
            <div class="seat"><a href="/home/web/seat/area/64">座 位</a></div>
        </div>
    </div>
    <div class="col-xs-12 col-md-4" id="lastmore" style="display:none!important;">
        <div class="rooms">
            <div class="seat"><a href="/web/seat/area/39">座 位</a></div>
        </div>
    </div>
    "#;

    #[test]
    fn parses_get_lib_num_json() {
        let (used, total) = parse_lib_seat_num_json("\r\n[{\"num\":674,\"sum\":1754}]\r\n").unwrap();
        assert_eq!(used, 674);
        assert_eq!(total, 1754);
    }

    #[test]
    fn rejects_empty_get_lib_num_json() {
        assert!(parse_lib_seat_num_json("[]").is_err());
    }

    #[test]
    fn parses_get_library_inside_count() {
        assert_eq!(parse_lib_inside_count("\r\n254\r\n").unwrap(), 254);
        assert!(parse_lib_inside_count("-").is_err());
    }

    #[test]
    fn parses_seat_buildings_html_and_skips_hidden_placeholder() {
        let buildings =
            parse_seat_buildings_html(SAMPLE_SEAT_OVERVIEW_HTML, DEFAULT_SEAT_BASE_URL).unwrap();
        assert_eq!(buildings.len(), 2);

        assert_eq!(buildings[0].area_id, Some(35));
        assert_eq!(buildings[0].building_name, "北馆(李文正馆)");
        assert_eq!(buildings[0].available_seats, 450);
        assert_eq!(buildings[0].total_seats, 878);
        assert_eq!(buildings[0].occupied_seats, 428);
        assert_eq!(
            buildings[0].booking_url.as_deref(),
            Some("https://seat.lib.tsinghua.edu.cn/home/web/seat/area/35")
        );

        assert_eq!(buildings[1].area_id, Some(64));
        assert_eq!(buildings[1].building_name, "西馆(逸夫馆)");
        assert_eq!(buildings[1].available_seats, 586);
        assert_eq!(buildings[1].total_seats, 876);
        assert_eq!(buildings[1].occupied_seats, 290);
    }
}
