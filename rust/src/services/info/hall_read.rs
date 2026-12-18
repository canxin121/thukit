//! Read-only adapter for Tsinghua Arts Education Center / New Tsinghua Xuetang
//! (`https://www.hall.tsinghua.edu.cn/`).
//!
//! Verified live public endpoints:
//! - `POST /info/topx/list/json` (`top`, `channelId`) — JSON listing by channel
//!   (`190` 演出, `191` 电影, `193` 艺术丛林, `194` 讲座) with `infoParamMap`
//!   containing show time (`ycsj`), ticket prices (`pj`), sale time (`spsj`),
//!   venue (`dz`), availability status (`zt`), and warm notice (`wxts`).
//! - `POST /info/calendar/list/json` (`date=YYYY-MM`, `channelId=153,154,155,156,159`)
//!   — monthly calendar JSON query with the same item schema.
//! - `GET /columnEx/pwzx_hdap/yc-dy-px-zl-jz/{page}` — paginated HTML schedule
//!   listing across all categories.
//! - `GET /info/pwzx_hdap/{id}` — event detail HTML page with full description,
//!   sale time, ticket price tiers, venue, status, and warm notice.

use std::collections::HashMap;

use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for Tsinghua Arts Education Center / New Tsinghua Xuetang.
pub const DEFAULT_HALL_BASE_URL: &str = "https://www.hall.tsinghua.edu.cn";

/// JSON endpoint returning top N events for a given channel.
pub const HALL_TOPX_PATH: &str = "/info/topx/list/json";

/// JSON endpoint returning events for a given `YYYY-MM` month.
pub const HALL_CALENDAR_PATH: &str = "/info/calendar/list/json";

/// Default comma-separated channel IDs used by the site's calendar widget.
pub const HALL_CALENDAR_CHANNEL_IDS: &str = "153,154,155,156,159";

/// Paginated HTML listing prefix (`/columnEx/pwzx_hdap/yc-dy-px-zl-jz/{page}`).
pub const HALL_EVENT_LIST_PATH_PREFIX: &str = "/columnEx/pwzx_hdap/yc-dy-px-zl-jz";

/// Event detail HTML path prefix (`/info/pwzx_hdap/{id}`).
pub const HALL_EVENT_DETAIL_PATH_PREFIX: &str = "/info/pwzx_hdap";

/// Public channel identifiers used by `/info/topx/list/json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HallChannel {
    /// 演出 (`channelId = 190`).
    Performance,
    /// 电影 (`channelId = 191`).
    Movie,
    /// 艺术丛林 (`channelId = 193`).
    ArtJungle,
    /// 讲座 (`channelId = 194`).
    Lecture,
    /// Arbitrary numeric channel ID.
    Custom(u32),
}

impl HallChannel {
    /// Returns the numeric channel ID expected by `/info/topx/list/json`.
    pub fn id(self) -> u32 {
        match self {
            Self::Performance => 190,
            Self::Movie => 191,
            Self::ArtJungle => 193,
            Self::Lecture => 194,
            Self::Custom(id) => id,
        }
    }
}

/// Summary of a performance, concert, movie, or lecture from Hall listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallEventSummary {
    pub id: u64,
    pub title: String,
    pub category: String,
    pub show_time: String,
    pub venue: String,
    pub ticket_price: Option<String>,
    pub sale_time: Option<String>,
    pub status: String,
    pub poster_url: Option<String>,
    pub detail_url: String,
    pub warm_notice: Option<String>,
}

/// Detailed metadata and body text for a single Hall event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallEventDetail {
    pub id: u64,
    pub title: String,
    pub show_time: String,
    pub venue: String,
    pub ticket_price: Option<String>,
    pub sale_time: Option<String>,
    pub status: String,
    pub warm_notice: Option<String>,
    pub poster_url: Option<String>,
    pub detail_url: String,
    pub description: String,
}

/// One page of events parsed from `/columnEx/pwzx_hdap/yc-dy-px-zl-jz/{page}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallEventPage {
    pub page: u32,
    pub total_pages: Option<u32>,
    pub events: Vec<HallEventSummary>,
}

/// Errors produced by [`HallAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum HallAdapterError {
    #[error("invalid hall query parameter: {0}")]
    InvalidInput(&'static str),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode hall JSON response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("hall API returned non-zero status code {code}")]
    UnexpectedResponseCode { code: i64 },
    #[error("failed to parse hall response: {0}")]
    Parse(String),
}

/// Read-only adapter for Tsinghua Arts Education Center / New Tsinghua Xuetang.
#[derive(Clone)]
pub struct HallAdapter {
    transport: CampusHttpTransport,
    base_url: String,
}

impl HallAdapter {
    /// Creates an adapter targeting `https://www.hall.tsinghua.edu.cn`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_url(transport, DEFAULT_HALL_BASE_URL)
    }

    /// Creates an adapter targeting a custom base URL (useful for testing).
    pub fn with_base_url(transport: CampusHttpTransport, base_url: impl Into<String>) -> Self {
        Self {
            transport,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Fetches the top `top` events for `channel` via `POST /info/topx/list/json`.
    pub async fn list_top_events(
        &self,
        channel: HallChannel,
        top: usize,
    ) -> Result<Vec<HallEventSummary>, HallAdapterError> {
        if top == 0 {
            return Err(HallAdapterError::InvalidInput("top must be at least 1"));
        }
        let endpoint = format!("{}{}", self.base_url, HALL_TOPX_PATH);
        let form = [
            ("top", top.to_string()),
            ("channelId", channel.id().to_string()),
        ];
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_hall_events_json(&body, &self.base_url)
    }

    /// Fetches events for a `YYYY-MM` month via `POST /info/calendar/list/json`.
    pub async fn list_calendar_events(
        &self,
        year_month: &str,
    ) -> Result<Vec<HallEventSummary>, HallAdapterError> {
        validate_year_month(year_month)?;
        let endpoint = format!("{}{}", self.base_url, HALL_CALENDAR_PATH);
        let form = [
            ("date", year_month),
            ("channelId", HALL_CALENDAR_CHANNEL_IDS),
        ];
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_hall_events_json(&body, &self.base_url)
    }

    /// Fetches one page (1-indexed) of all events from the paginated HTML schedule.
    pub async fn list_events_page(&self, page: u32) -> Result<HallEventPage, HallAdapterError> {
        if page == 0 {
            return Err(HallAdapterError::InvalidInput("page must be at least 1"));
        }
        let endpoint = format!("{}{}/{}", self.base_url, HALL_EVENT_LIST_PATH_PREFIX, page);
        let html = self.transport.get_text(&endpoint).await?;
        parse_hall_events_page_html(&html, page, &self.base_url)
    }

    /// Fetches and parses the detail page `/info/pwzx_hdap/{event_id}`.
    pub async fn get_event_detail(&self, event_id: u64) -> Result<HallEventDetail, HallAdapterError> {
        if event_id == 0 {
            return Err(HallAdapterError::InvalidInput("event_id must be non-zero"));
        }
        let endpoint = format!("{}{}/{}", self.base_url, HALL_EVENT_DETAIL_PATH_PREFIX, event_id);
        let html = self.transport.get_text(&endpoint).await?;
        parse_hall_event_detail_html(&html, event_id, &self.base_url)
    }
}

#[derive(Debug, Deserialize)]
struct RawHallListResponse {
    code: i64,
    #[serde(default)]
    infos: Vec<RawHallInfo>,
}

#[derive(Debug, Deserialize)]
struct RawHallInfo {
    id: u64,
    title: String,
    #[serde(default)]
    pubtime: Option<String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    channel: Option<RawHallChannel>,
    #[serde(default, rename = "infoParamMap")]
    info_param_map: HashMap<String, RawHallParam>,
}

#[derive(Debug, Deserialize)]
struct RawHallChannel {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct RawHallParam {
    #[serde(default)]
    value: Option<String>,
}

/// Parses the JSON payload returned by `/info/topx/list/json` or
/// `/info/calendar/list/json`.
pub fn parse_hall_events_json(
    body: &str,
    base_url: &str,
) -> Result<Vec<HallEventSummary>, HallAdapterError> {
    let payload: RawHallListResponse = serde_json::from_str(body)?;
    if payload.code != 0 {
        return Err(HallAdapterError::UnexpectedResponseCode { code: payload.code });
    }
    let origin = base_url.trim_end_matches('/');
    let mut events = Vec::with_capacity(payload.infos.len());
    for info in payload.infos {
        let param = |key: &str| -> Option<String> {
            info.info_param_map
                .get(key)
                .and_then(|p| p.value.as_deref())
                .map(clean_html_breaks)
                .filter(|v| !v.is_empty())
        };
        let show_time = param("ycsj")
            .or_else(|| info.pubtime.as_deref().map(str::trim).map(str::to_owned))
            .unwrap_or_default();
        let category = info
            .channel
            .map(|c| c.name.trim().to_owned())
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| String::from("活动"));
        let poster_url = info
            .image
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|src| resolve_url(origin, src));
        events.push(HallEventSummary {
            id: info.id,
            title: normalize_inline_text(&info.title),
            category,
            show_time,
            venue: param("dz").unwrap_or_default(),
            ticket_price: param("pj"),
            sale_time: param("spsj"),
            status: param("zt").unwrap_or_default(),
            poster_url,
            detail_url: format!("{}{}/{}", origin, HALL_EVENT_DETAIL_PATH_PREFIX, info.id),
            warm_notice: param("wxts"),
        });
    }
    Ok(events)
}

/// Parses a paginated event listing HTML page from
/// `/columnEx/pwzx_hdap/yc-dy-px-zl-jz/{page}`.
pub fn parse_hall_events_page_html(
    html: &str,
    page: u32,
    base_url: &str,
) -> Result<HallEventPage, HallAdapterError> {
    let document = Html::parse_document(html);
    let origin = base_url.trim_end_matches('/');

    let card_sel = Selector::parse("div.list.clearfix").expect("static selector");
    let cat_sel = Selector::parse("h5 i").expect("static selector");
    let day_sel = Selector::parse("b.size_40").expect("static selector");
    let time_sel = Selector::parse("b.size_bg").expect("static selector");
    let date_span_sel = Selector::parse("span.clearfix").expect("static selector");
    let title_link_sel = Selector::parse("ul.hd_list h3 a[href]").expect("static selector");
    let img_sel = Selector::parse("img[src]").expect("static selector");
    let money_sel = Selector::parse("ul.hd_list li.money").expect("static selector");
    let add_sel = Selector::parse("ul.hd_list li.add").expect("static selector");
    let status_sel = Selector::parse("ul.hd_list li.checkbox").expect("static selector");
    let page_link_sel = Selector::parse("a[href*='/columnEx/pwzx_hdap/']").expect("static selector");

    let mut events = Vec::new();
    for card in document.select(&card_sel) {
        let Some(title_link) = card.select(&title_link_sel).next() else {
            continue;
        };
        let Some(href) = title_link.value().attr("href") else {
            continue;
        };
        let Some(id) = extract_trailing_u64(href) else {
            continue;
        };
        let title = normalize_inline_text(&collect_text(title_link));
        if title.is_empty() {
            continue;
        }
        let category = card
            .select(&cat_sel)
            .next()
            .map(|el| normalize_inline_text(&collect_text(el)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("活动"));

        let show_time = extract_card_show_time(card, &date_span_sel, &day_sel, &time_sel);
        let ticket_price = card
            .select(&money_sel)
            .next()
            .map(collect_multiline_text)
            .filter(|s| !s.is_empty());
        let venue = card
            .select(&add_sel)
            .next()
            .map(|el| normalize_inline_text(&collect_text(el)))
            .unwrap_or_default();
        let status = card
            .select(&status_sel)
            .next()
            .map(|el| normalize_inline_text(&collect_text(el)))
            .unwrap_or_default();
        let poster_url = card
            .select(&img_sel)
            .next()
            .and_then(|img| img.value().attr("src"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|src| resolve_url(origin, src));

        events.push(HallEventSummary {
            id,
            title,
            category,
            show_time,
            venue,
            ticket_price,
            sale_time: None,
            status,
            poster_url,
            detail_url: resolve_url(origin, href),
            warm_notice: None,
        });
    }

    let total_pages = document
        .select(&page_link_sel)
        .filter_map(|a| a.value().attr("href"))
        .filter_map(extract_trailing_u64)
        .filter_map(|n| u32::try_from(n).ok())
        .max();

    Ok(HallEventPage {
        page,
        total_pages,
        events,
    })
}

/// Parses an event detail HTML page from `/info/pwzx_hdap/{event_id}`.
pub fn parse_hall_event_detail_html(
    html: &str,
    event_id: u64,
    base_url: &str,
) -> Result<HallEventDetail, HallAdapterError> {
    let document = Html::parse_document(html);
    let origin = base_url.trim_end_matches('/');

    let title_sel = Selector::parse("div.xinXi h2").expect("static selector");
    let poster_sel = Selector::parse("div.column_1 div.list img[src]").expect("static selector");
    let show_time_sel = Selector::parse("ul.hd_list li.time_1").expect("static selector");
    let money_sel = Selector::parse("ul.hd_list li.money").expect("static selector");
    let sale_time_sel = Selector::parse("ul.hd_list li.time_2").expect("static selector");
    let venue_sel = Selector::parse("ul.hd_list li.add").expect("static selector");
    let status_sel = Selector::parse("ul.hd_list li.checkbox").expect("static selector");
    let notice_sel = Selector::parse("ul.hd_list div.line p").expect("static selector");
    let body_sel = Selector::parse("div.xqy_p").expect("static selector");

    let title = document
        .select(&title_sel)
        .next()
        .map(|el| normalize_inline_text(&collect_text(el)))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| HallAdapterError::Parse("missing event title in detail page".to_owned()))?;

    let show_time = document
        .select(&show_time_sel)
        .next()
        .map(|el| normalize_inline_text(&collect_text(el)))
        .unwrap_or_default();
    let ticket_price = document
        .select(&money_sel)
        .next()
        .map(collect_multiline_text)
        .filter(|s| !s.is_empty());
    let sale_time = document
        .select(&sale_time_sel)
        .next()
        .map(|el| normalize_inline_text(&collect_text(el)))
        .filter(|s| !s.is_empty());
    let venue = document
        .select(&venue_sel)
        .next()
        .map(|el| normalize_inline_text(&collect_text(el)))
        .unwrap_or_default();
    let status = document
        .select(&status_sel)
        .next()
        .map(|el| normalize_inline_text(&collect_text(el)))
        .unwrap_or_default();
    let warm_notice = document
        .select(&notice_sel)
        .next()
        .map(collect_multiline_text)
        .filter(|s| !s.is_empty());
    let poster_url = document
        .select(&poster_sel)
        .next()
        .and_then(|img| img.value().attr("src"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|src| resolve_url(origin, src));
    let description = document
        .select(&body_sel)
        .next()
        .map(collect_paragraphs_text)
        .unwrap_or_default();

    Ok(HallEventDetail {
        id: event_id,
        title,
        show_time,
        venue,
        ticket_price,
        sale_time,
        status,
        warm_notice,
        poster_url,
        detail_url: format!("{}{}/{}", origin, HALL_EVENT_DETAIL_PATH_PREFIX, event_id),
        description,
    })
}

fn validate_year_month(value: &str) -> Result<(), HallAdapterError> {
    let bytes = value.as_bytes();
    if bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..].iter().all(u8::is_ascii_digit)
    {
        Ok(())
    } else {
        Err(HallAdapterError::InvalidInput(
            "year_month must match YYYY-MM",
        ))
    }
}

fn extract_card_show_time(
    card: ElementRef<'_>,
    date_span_sel: &Selector,
    day_sel: &Selector,
    time_sel: &Selector,
) -> String {
    let Some(span) = card.select(date_span_sel).next() else {
        return String::new();
    };
    let day = span
        .select(day_sel)
        .next()
        .map(|el| normalize_inline_text(&collect_text(el)))
        .unwrap_or_default();
    let time = span
        .select(time_sel)
        .next()
        .map(|el| normalize_inline_text(&collect_text(el)))
        .unwrap_or_default();
    let full = normalize_inline_text(&collect_text(span));
    let year_month = full
        .split_whitespace()
        .find(|token| {
            let b = token.as_bytes();
            b.len() == 7
                && b[4] == b'-'
                && b[..4].iter().all(u8::is_ascii_digit)
                && b[5..].iter().all(u8::is_ascii_digit)
        })
        .unwrap_or("");
    match (!year_month.is_empty(), !day.is_empty(), !time.is_empty()) {
        (true, true, true) => format!("{year_month}-{day} {time}"),
        (true, true, false) => format!("{year_month}-{day}"),
        _ => full,
    }
}

fn extract_trailing_u64(path: &str) -> Option<u64> {
    let trimmed = path.split('?').next()?.trim_end_matches('/');
    trimmed.rsplit('/').next()?.parse::<u64>().ok()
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

fn collect_text(el: ElementRef<'_>) -> String {
    el.text().collect::<Vec<_>>().join(" ")
}

fn collect_multiline_text(el: ElementRef<'_>) -> String {
    clean_html_breaks(&el.inner_html())
}

fn collect_paragraphs_text(el: ElementRef<'_>) -> String {
    let p_sel = Selector::parse("p").expect("static selector");
    let mut lines = Vec::new();
    for p in el.select(&p_sel) {
        let text = normalize_inline_text(&collect_text(p));
        if !text.is_empty() && lines.last().map(String::as_str) != Some(text.as_str()) {
            lines.push(text);
        }
    }
    if lines.is_empty() {
        normalize_inline_text(&collect_text(el))
    } else {
        lines.join("\n")
    }
}

fn clean_html_breaks(raw: &str) -> String {
    let replaced = raw
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("<BR/>", "\n")
        .replace("<BR />", "\n")
        .replace("<BR>", "\n")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let fragment = Html::parse_fragment(&replaced);
    let plain: String = fragment.root_element().text().collect();
    plain
        .lines()
        .map(normalize_inline_text)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize_inline_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_TOPX_JSON: &str = r#"{
        "code": 0,
        "infos": [
            {
                "id": 5684,
                "title": "清华大学2027新年音乐会——意大利爱乐乐团",
                "pubtime": "2027-01-01 19:30:00",
                "image": "/upload_files/image/1796022736620_57.jpg",
                "channel": { "id": 153, "name": "演出" },
                "infoParamMap": {
                    "ycsj": { "value": "2027年1月1日（周五）19:30" },
                    "pj": { "value": "580/480/380/280/180/80/40元<br>\r\n*40元票价仅对清华学生开放" },
                    "spsj": { "value": "2026年11月30日（周一）13:00" },
                    "dz": { "value": "新清华学堂" },
                    "zt": { "value": "售票中" },
                    "wxts": { "value": "演出时长约100分钟，含中场休息15分钟。" }
                }
            }
        ]
    }"#;

    const SAMPLE_LIST_HTML: &str = r##"
    <div class="list clearfix">
        <div class="timemain_a">
            <h5><i>演出</i></h5>
            <div style="position:relative;">
                <span class="clearfix"><b class="size_40">01</b>2027-01<br /><b class="size_bg">19:30</b></span>
                <a href="/info/pwzx_hdap/5684"><img src="/upload_files/image/1796022736620_57.jpg" /></a>
            </div>
            <ul class="hd_list">
                <h3 class="yahei"><a href="/info/pwzx_hdap/5684">清华大学2027新年音乐会——意大利爱乐乐团</a></h3>
                <li class="money">580/480/380/280/180/80/40元<br>*40元票价仅对清华学生开放<br/></li>
                <li class="add">新清华学堂<br/></li>
                <li class="checkbox"><a href="/info/pwzx_hdap/5684">售票中<br/></a></li>
            </ul>
        </div>
    </div>
    <div class="pages">
        <a href="/columnEx/pwzx_hdap/yc-dy-px-zl-jz/1">1</a>
        <a href="/columnEx/pwzx_hdap/yc-dy-px-zl-jz/109">109</a>
    </div>
    "##;

    const SAMPLE_DETAIL_HTML: &str = r##"
    <div class="xinXi"><h2 class="yahei xqy">清华大学2027新年音乐会——意大利爱乐乐团</h2></div>
    <div class="column_1">
        <div class="list clearfix">
            <a href="#"><img src="/upload_files/image/1796022736620_57.jpg" /></a>
            <ul class="hd_list">
                <li class="time_1">2027年1月1日（周五）19:30<br/></li>
                <li class="money">580/480/380/280/180/80/40元<br>*40元票价仅对清华学生开放<br/></li>
                <li class="time_2">2026年11月30日（周一）13:00<br/></li>
                <li class="add">新清华学堂<br/></li>
                <li class="checkbox"><a href="">售票中<br/></a></li>
                <div class="line"><p>演出时长约100分钟，含中场休息15分钟。</p></div>
            </ul>
        </div>
        <div class="xqy_p">
            <p>来自地中海的意大利爱乐乐团将在新清华学堂献上热情温暖的意大利之声。</p>
            <p>乐团指挥 尼古拉·马拉斯科</p>
        </div>
    </div>
    "##;

    #[test]
    fn parses_topx_json_summary() {
        let events = parse_hall_events_json(SAMPLE_TOPX_JSON, DEFAULT_HALL_BASE_URL).unwrap();
        assert_eq!(events.len(), 1);
        let ev = &events[0];
        assert_eq!(ev.id, 5684);
        assert_eq!(ev.category, "演出");
        assert_eq!(ev.show_time, "2027年1月1日（周五）19:30");
        assert_eq!(ev.venue, "新清华学堂");
        assert_eq!(ev.status, "售票中");
        assert_eq!(
            ev.ticket_price.as_deref(),
            Some("580/480/380/280/180/80/40元\n*40元票价仅对清华学生开放")
        );
        assert_eq!(ev.sale_time.as_deref(), Some("2026年11月30日（周一）13:00"));
        assert_eq!(
            ev.detail_url,
            "https://www.hall.tsinghua.edu.cn/info/pwzx_hdap/5684"
        );
        assert_eq!(
            ev.poster_url.as_deref(),
            Some("https://www.hall.tsinghua.edu.cn/upload_files/image/1796022736620_57.jpg")
        );
    }

    #[test]
    fn parses_paginated_html_list() {
        let page = parse_hall_events_page_html(SAMPLE_LIST_HTML, 1, DEFAULT_HALL_BASE_URL).unwrap();
        assert_eq!(page.page, 1);
        assert_eq!(page.total_pages, Some(109));
        assert_eq!(page.events.len(), 1);
        let ev = &page.events[0];
        assert_eq!(ev.id, 5684);
        assert_eq!(ev.show_time, "2027-01-01 19:30");
        assert_eq!(ev.venue, "新清华学堂");
        assert_eq!(ev.status, "售票中");
    }

    #[test]
    fn parses_event_detail_html() {
        let detail =
            parse_hall_event_detail_html(SAMPLE_DETAIL_HTML, 5684, DEFAULT_HALL_BASE_URL).unwrap();
        assert_eq!(detail.id, 5684);
        assert_eq!(detail.title, "清华大学2027新年音乐会——意大利爱乐乐团");
        assert_eq!(detail.show_time, "2027年1月1日（周五）19:30");
        assert_eq!(detail.sale_time.as_deref(), Some("2026年11月30日（周一）13:00"));
        assert_eq!(detail.venue, "新清华学堂");
        assert_eq!(detail.status, "售票中");
        assert_eq!(
            detail.warm_notice.as_deref(),
            Some("演出时长约100分钟，含中场休息15分钟。")
        );
        assert!(detail.description.contains("意大利爱乐乐团"));
        assert!(detail.description.contains("尼古拉·马拉斯科"));
    }

    #[test]
    fn rejects_invalid_year_month_and_nonzero_code() {
        assert!(validate_year_month("2026-12").is_ok());
        assert!(validate_year_month("202612").is_err());
        let err = parse_hall_events_json(r#"{"code": 1, "infos": []}"#, DEFAULT_HALL_BASE_URL)
            .unwrap_err();
        assert!(matches!(err, HallAdapterError::UnexpectedResponseCode { code: 1 }));
    }
}
