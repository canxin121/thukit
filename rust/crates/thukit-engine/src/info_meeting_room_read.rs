//! Read-only INFO portal built-in meeting room listing (`/f/info/hysyd_fg/hysyd_hysb/list`).
//!
//! Strictly read-only: exposes the data model, HTML list parser, and authenticated
//! read fetchers reusing [`InfoClient`] and [`CampusHttpTransport`]. Booking
//! submission and other write operations are intentionally omitted and handled
//! via WebView.

use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, LOCATION},
};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::campus_html::{self, PageClass};
use crate::info_client::InfoClient;
use crate::transport::{CampusHttpTransport, TransportError};

/// Relative path of the INFO portal meeting room listing page.
pub const INFO_MEETING_ROOM_LIST_PATH: &str = "/f/info/hysyd_fg/hysyd_hysb/list";

const MAX_MEETING_ROOM_HTML_BYTES: usize = 4 * 1024 * 1024;
const MAX_MEETING_ROOMS: usize = 2_048;

/// One meeting room entry parsed from `/f/info/hysyd_fg/hysyd_hysb/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoMeetingRoom {
    pub room_id: Option<String>,
    pub name: String,
    pub building_or_location: Option<String>,
    pub department: Option<String>,
    pub capacity: Option<u32>,
    pub equipment: Vec<String>,
    pub status: Option<String>,
    pub contact: Option<String>,
    pub remark: Option<String>,
    pub detail_url: Option<String>,
}

/// Paginated or full read-only list of INFO meeting rooms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoMeetingRoomList {
    pub rooms: Vec<InfoMeetingRoom>,
    pub total: Option<usize>,
    pub page: Option<u32>,
    pub total_pages: Option<u32>,
}

/// Errors produced when fetching or parsing INFO meeting room listings.
#[derive(Debug, Error)]
pub enum InfoMeetingRoomError {
    #[error("invalid INFO meeting room URL: {0}")]
    InvalidUrl(String),
    #[error("meeting room HTTP transport failed")]
    Transport(#[from] TransportError),
    #[error("meeting room endpoint returned HTTP status {status}")]
    HttpStatus { status: StatusCode },
    #[error("INFO session expired or login required")]
    SessionExpired,
    #[error("meeting room response came from an unexpected origin")]
    UnexpectedOrigin,
    #[error("meeting room response body is empty")]
    EmptyBody,
    #[error("meeting room response body exceeded maximum size")]
    ResponseTooLarge,
    #[error("failed to parse meeting room HTML: {0}")]
    Parse(String),
}

/// Fetches the INFO portal meeting room list page (read-only) using an existing
/// [`InfoClient`] configuration and shared [`CampusHttpTransport`].
pub async fn fetch_info_meeting_rooms(
    info_client: &InfoClient,
    transport: &CampusHttpTransport,
) -> Result<InfoMeetingRoomList, InfoMeetingRoomError> {
    fetch_info_meeting_rooms_with_query(info_client, transport, &[]).await
}

/// Fetches the INFO portal meeting room list page with optional query filters
/// (such as pagination or keyword filters), strictly read-only via `GET`.
pub async fn fetch_info_meeting_rooms_with_query(
    info_client: &InfoClient,
    transport: &CampusHttpTransport,
    query: &[(&str, &str)],
) -> Result<InfoMeetingRoomList, InfoMeetingRoomError> {
    let base_url = &info_client.config().base_url;
    let mut target = base_url
        .join(INFO_MEETING_ROOM_LIST_PATH)
        .map_err(|err| InfoMeetingRoomError::InvalidUrl(err.to_string()))?;
    if !same_origin(base_url, &target) {
        return Err(InfoMeetingRoomError::UnexpectedOrigin);
    }
    if !query.is_empty() {
        let mut pairs = target.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, v);
        }
    }

    let response = transport
        .send(
            transport
                .client()
                .get(target)
                .header(ACCEPT, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8"),
        )
        .await
        .map_err(|err| InfoMeetingRoomError::Transport(TransportError::Request(err)))?;

    let status = response.status();
    let final_url = response.url().clone();
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    if status == StatusCode::UNAUTHORIZED
        || status == StatusCode::FORBIDDEN
        || looks_like_login_url(&final_url, &info_client.config().login_path_hints)
        || location.as_deref().is_some_and(|loc| {
            final_url
                .join(loc)
                .ok()
                .is_some_and(|u| looks_like_login_url(&u, &info_client.config().login_path_hints))
        })
    {
        return Err(InfoMeetingRoomError::SessionExpired);
    }

    if !same_origin(base_url, &final_url) {
        return Err(InfoMeetingRoomError::UnexpectedOrigin);
    }

    let body = crate::telemetry::timing::read_text(response)
        .await
        .map_err(|err| InfoMeetingRoomError::Transport(TransportError::Decode(err)))?;
    if body.len() > MAX_MEETING_ROOM_HTML_BYTES {
        return Err(InfoMeetingRoomError::ResponseTooLarge);
    }

    if matches!(
        campus_html::classify_page(&body),
        PageClass::Login | PageClass::Expired
    ) || info_client
        .config()
        .expired_markers
        .iter()
        .any(|marker| body.contains(marker.as_str()))
    {
        return Err(InfoMeetingRoomError::SessionExpired);
    }

    if !status.is_success() {
        return Err(InfoMeetingRoomError::HttpStatus { status });
    }

    parse_info_meeting_room_list_html(&body)
}

/// Parses the HTML returned by `/f/info/hysyd_fg/hysyd_hysb/list` into a
/// read-only [`InfoMeetingRoomList`].
pub fn parse_info_meeting_room_list_html(
    html: &str,
) -> Result<InfoMeetingRoomList, InfoMeetingRoomError> {
    let trimmed = html.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(InfoMeetingRoomError::EmptyBody);
    }
    if matches!(
        campus_html::classify_page(trimmed),
        PageClass::Login | PageClass::Expired
    ) || looks_like_login_html(trimmed)
    {
        return Err(InfoMeetingRoomError::SessionExpired);
    }

    let doc = Html::parse_document(trimmed);
    let (total, page, total_pages) = extract_pagination(&doc);

    if let Some(rooms) = parse_meeting_room_tables(&doc)? {
        return Ok(InfoMeetingRoomList {
            total: total.or(Some(rooms.len())),
            rooms,
            page,
            total_pages,
        });
    }

    if let Some(rooms) = parse_meeting_room_cards(&doc) {
        return Ok(InfoMeetingRoomList {
            total: total.or(Some(rooms.len())),
            rooms,
            page,
            total_pages,
        });
    }

    let full_text = collapse_ws(&doc.root_element().text().collect::<Vec<_>>().join(" "));
    if is_empty_state_text(&full_text) {
        return Ok(InfoMeetingRoomList {
            rooms: Vec::new(),
            total: Some(0),
            page,
            total_pages,
        });
    }

    Err(InfoMeetingRoomError::Parse(
        "no recognizable meeting room table or card list found".to_owned(),
    ))
}

#[derive(Debug, Default)]
struct ColumnMap {
    name: Option<usize>,
    location: Option<usize>,
    department: Option<usize>,
    capacity: Option<usize>,
    equipment: Option<usize>,
    status: Option<usize>,
    contact: Option<usize>,
    remark: Option<usize>,
}

impl ColumnMap {
    fn from_headers(headers: &[String]) -> Option<Self> {
        let mut map = Self::default();
        for (idx, h) in headers.iter().enumerate() {
            let clean = h.replace(' ', "");
            if map.name.is_none()
                && (clean.contains("会议室名称")
                    || clean.contains("会议室")
                    || clean == "名称"
                    || clean.contains("房间名称"))
            {
                map.name = Some(idx);
            } else if map.location.is_none()
                && (clean.contains("地点")
                    || clean.contains("位置")
                    || clean.contains("楼宇")
                    || clean.contains("房间号")
                    || clean.contains("地址"))
            {
                map.location = Some(idx);
            } else if map.department.is_none()
                && (clean.contains("所属单位")
                    || clean.contains("管理部门")
                    || clean.contains("单位")
                    || clean.contains("部门")
                    || clean.contains("院系"))
            {
                map.department = Some(idx);
            } else if map.capacity.is_none()
                && (clean.contains("容纳")
                    || clean.contains("人数")
                    || clean.contains("座位数")
                    || clean.contains("容量"))
            {
                map.capacity = Some(idx);
            } else if map.equipment.is_none()
                && (clean.contains("设备") || clean.contains("设施") || clean.contains("配置"))
            {
                map.equipment = Some(idx);
            } else if map.status.is_none() && clean.contains("状态") {
                map.status = Some(idx);
            } else if map.contact.is_none()
                && (clean.contains("联系") || clean.contains("电话") || clean.contains("管理员"))
            {
                map.contact = Some(idx);
            } else if map.remark.is_none()
                && (clean.contains("备注") || clean.contains("说明") || clean.contains("简介"))
            {
                map.remark = Some(idx);
            }
        }

        // Require at least a name column plus one domain column (or a meeting-room-specific header).
        let recognized = [
            map.location,
            map.department,
            map.capacity,
            map.equipment,
            map.status,
            map.contact,
            map.remark,
        ]
        .iter()
        .filter(|c| c.is_some())
        .count();

        if map.name.is_some() && recognized >= 1 {
            Some(map)
        } else {
            None
        }
    }
}

fn parse_meeting_room_tables(
    doc: &Html,
) -> Result<Option<Vec<InfoMeetingRoom>>, InfoMeetingRoomError> {
    let table_sel = Selector::parse("table").unwrap();
    let tr_sel = Selector::parse("tr").unwrap();
    let th_sel = Selector::parse("th").unwrap();
    let td_sel = Selector::parse("td").unwrap();

    for table in doc.select(&table_sel) {
        let rows: Vec<ElementRef<'_>> = table.select(&tr_sel).collect();
        if rows.is_empty() {
            continue;
        }

        let mut col_map: Option<ColumnMap> = None;
        let mut header_row_idx = 0usize;
        for (idx, row) in rows.iter().enumerate() {
            let mut cells: Vec<String> = row.select(&th_sel).map(element_clean_text).collect();
            if cells.is_empty() {
                cells = row.select(&td_sel).map(element_clean_text).collect();
            }
            if let Some(found) = ColumnMap::from_headers(&cells) {
                col_map = Some(found);
                header_row_idx = idx;
                break;
            }
        }

        let Some(cols) = col_map else {
            continue;
        };

        let mut rooms = Vec::new();
        for row in rows.iter().skip(header_row_idx + 1) {
            let tds: Vec<ElementRef<'_>> = row.select(&td_sel).collect();
            if tds.is_empty() {
                continue;
            }
            if tds.len() == 1 && is_empty_state_text(&element_clean_text(tds[0])) {
                continue;
            }
            let name_idx = cols.name.unwrap_or(0);
            let Some(name_cell) = tds.get(name_idx) else {
                continue;
            };
            let name = element_clean_text(*name_cell);
            if name.is_empty() || name == "会议室名称" || is_empty_state_text(&name) {
                continue;
            }

            let cell_opt = |idx: Option<usize>| -> Option<String> {
                idx.and_then(|i| tds.get(i))
                    .map(|el| element_clean_text(*el))
                    .filter(|s| !s.is_empty() && s != "-" && s != "--")
            };

            let detail_url = extract_detail_url(*row);
            let room_id = extract_room_id(*row, detail_url.as_deref());
            let capacity = cell_opt(cols.capacity).and_then(|s| parse_capacity(&s));
            let equipment = cell_opt(cols.equipment)
                .map(|s| split_equipment(&s))
                .unwrap_or_default();

            rooms.push(InfoMeetingRoom {
                room_id,
                name,
                building_or_location: cell_opt(cols.location),
                department: cell_opt(cols.department),
                capacity,
                equipment,
                status: cell_opt(cols.status),
                contact: cell_opt(cols.contact),
                remark: cell_opt(cols.remark),
                detail_url,
            });
            if rooms.len() >= MAX_MEETING_ROOMS {
                break;
            }
        }

        return Ok(Some(rooms));
    }

    Ok(None)
}

fn parse_meeting_room_cards(doc: &Html) -> Option<Vec<InfoMeetingRoom>> {
    let card_sel = Selector::parse(
        "[data-hysid], [data-room-id], .hys-item, .room-item, .meeting-room-item, .hysyd-item",
    )
    .ok()?;
    let title_sel =
        Selector::parse("h1, h2, h3, h4, .title, .name, .room-name, .hys-name, a").ok()?;

    let cards: Vec<ElementRef<'_>> = doc.select(&card_sel).collect();
    if cards.is_empty() {
        return None;
    }

    let mut rooms = Vec::new();
    for card in cards.into_iter().take(MAX_MEETING_ROOMS) {
        let name = card
            .select(&title_sel)
            .map(element_clean_text)
            .find(|t| !t.is_empty())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let text = element_clean_text(card);
        let detail_url = extract_detail_url(card);
        let room_id = card
            .value()
            .attr("data-hysid")
            .or_else(|| card.value().attr("data-room-id"))
            .or_else(|| card.value().attr("data-id"))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| extract_room_id(card, detail_url.as_deref()));

        let building_or_location =
            extract_labeled_value(&text, &["地点：", "地点:", "位置：", "位置:"]);
        let department =
            extract_labeled_value(&text, &["所属单位：", "所属单位:", "部门：", "部门:"]);
        let capacity =
            extract_labeled_value(&text, &["容纳人数：", "容纳人数:", "人数：", "人数:"])
                .and_then(|v| parse_capacity(&v));
        let equipment = extract_labeled_value(&text, &["设备：", "设备:", "设施：", "设施:"])
            .map(|v| split_equipment(&v))
            .unwrap_or_default();
        let status = extract_labeled_value(&text, &["状态：", "状态:"]);
        let contact = extract_labeled_value(&text, &["联系方式：", "联系方式:", "电话：", "电话:"]);
        let remark = extract_labeled_value(&text, &["备注：", "备注:"]);

        rooms.push(InfoMeetingRoom {
            room_id,
            name,
            building_or_location,
            department,
            capacity,
            equipment,
            status,
            contact,
            remark,
            detail_url,
        });
    }

    if rooms.is_empty() { None } else { Some(rooms) }
}

fn extract_detail_url(el: ElementRef<'_>) -> Option<String> {
    let a_sel = Selector::parse("a[href]").ok()?;
    for a in el.select(&a_sel) {
        let Some(href) = a.value().attr("href").map(str::trim) else {
            continue;
        };
        if href.is_empty() || href == "#" || href.to_ascii_lowercase().starts_with("javascript:") {
            continue;
        }
        return Some(href.to_owned());
    }
    None
}

fn extract_room_id(el: ElementRef<'_>, detail_url: Option<&str>) -> Option<String> {
    for attr in ["data-hysid", "data-room-id", "data-id", "id"] {
        if let Some(val) = el.value().attr(attr).map(str::trim)
            && !val.is_empty()
            && !val.eq_ignore_ascii_case("null")
        {
            return Some(val.to_owned());
        }
    }

    if let Some(href) = detail_url {
        for key in ["hysid=", "roomId=", "id="] {
            if let Some(pos) = href.find(key) {
                let rest = &href[pos + key.len()..];
                let val: String = rest
                    .chars()
                    .take_while(|c| *c != '&' && *c != '#')
                    .collect();
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }
    }

    let onclick_sel = Selector::parse("[onclick]").ok()?;
    for node in el.select(&onclick_sel) {
        if let Some(onclick) = node.value().attr("onclick")
            && let Some(arg) = extract_first_quoted_arg(onclick)
        {
            return Some(arg);
        }
    }
    None
}

fn extract_first_quoted_arg(js: &str) -> Option<String> {
    for quote in ['\'', '"'] {
        if let Some(start) = js.find(quote) {
            let rest = &js[start + 1..];
            if let Some(end) = rest.find(quote) {
                let candidate = rest[..end].trim();
                if !candidate.is_empty() && candidate.len() <= 128 {
                    return Some(candidate.to_owned());
                }
            }
        }
    }
    None
}

fn extract_pagination(doc: &Html) -> (Option<usize>, Option<u32>, Option<u32>) {
    let text = collapse_ws(&doc.root_element().text().collect::<Vec<_>>().join(" "));
    let total = extract_number_between(&text, "共", "条").and_then(|n| usize::try_from(n).ok());

    let mut page = None;
    let mut total_pages = None;
    for (pos, _) in text.match_indices("第") {
        let rest = &text[pos + "第".len()..];
        let trimmed = rest.trim_start();
        let digits1: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits1.is_empty() {
            let after1 = trimmed[digits1.len()..].trim_start();
            if let Some(after_slash) = after1.strip_prefix('/') {
                let after_slash = after_slash.trim_start();
                let digits2: String = after_slash
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if !digits2.is_empty() {
                    page = digits1.parse::<u32>().ok();
                    total_pages = digits2.parse::<u32>().ok();
                    if page.is_some() && total_pages.is_some() {
                        break;
                    }
                }
            }
        }
    }
    (total, page, total_pages)
}

fn extract_number_between(text: &str, prefix: &str, suffix: &str) -> Option<u64> {
    for (pos, _) in text.match_indices(prefix) {
        let start = pos + prefix.len();
        let rest = text[start..].trim_start();
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        let after = rest[digits.len()..].trim_start();
        if after.starts_with(suffix)
            && let Ok(val) = digits.parse::<u64>()
        {
            return Some(val);
        }
    }
    None
}

fn extract_labeled_value(text: &str, labels: &[&str]) -> Option<String> {
    for label in labels {
        if let Some(pos) = text.find(label) {
            let rest = text[pos + label.len()..].trim_start();
            let value = rest
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .trim_matches(|c| matches!(c, '；' | ';' | '，' | ','));
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

fn parse_capacity(text: &str) -> Option<u32> {
    let digits: String = text
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u32>().ok()
    }
}

fn split_equipment(text: &str) -> Vec<String> {
    text.split(['、', '，', ',', '；', ';', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "无" && *s != "-")
        .map(str::to_owned)
        .collect()
}

fn element_clean_text(el: ElementRef<'_>) -> String {
    collapse_ws(&el.text().collect::<Vec<_>>().join(" "))
}

fn collapse_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_empty_state_text(text: &str) -> bool {
    text.contains("暂无数据")
        || text.contains("暂无会议室")
        || text.contains("没有找到")
        || text.contains("无记录")
}

fn looks_like_login_html(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    html.contains("请重新登录")
        || html.contains("请先登录")
        || html.contains("会话已过期")
        || lower.contains("id.tsinghua.edu.cn/do/off/ui/auth/login")
}

fn looks_like_login_url(url: &Url, login_path_hints: &[String]) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    host == "id.tsinghua.edu.cn"
        || login_path_hints
            .iter()
            .any(|hint| path.contains(&hint.to_ascii_lowercase()))
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_meeting_room_table_extracts_rooms_and_pagination() {
        let html = r#"
        <!DOCTYPE html>
        <html>
        <body>
            <table class="table">
                <thead>
                    <tr>
                        <th>会议室名称</th>
                        <th>地点</th>
                        <th>所属单位</th>
                        <th>容纳人数</th>
                        <th>设备配置</th>
                        <th>状态</th>
                        <th>联系方式</th>
                        <th>备注</th>
                    </tr>
                </thead>
                <tbody>
                    <tr data-hysid="HYS001">
                        <td><a href="/f/info/hysyd_fg/hysyd_hysb/detail?hysid=HYS001">甲所第一会议室</a></td>
                        <td>甲所二层201</td>
                        <td>校长办公室</td>
                        <td>40人</td>
                        <td>投影仪、音响、视频会议</td>
                        <td>可预订</td>
                        <td>62781234</td>
                        <td>需提前一天申请</td>
                    </tr>
                    <tr>
                        <td><a href="/f/info/hysyd_fg/hysyd_hysb/detail?id=HYS002">工字厅东厅</a></td>
                        <td>工字厅</td>
                        <td>党办校办</td>
                        <td>25</td>
                        <td>无</td>
                        <td>维护中</td>
                        <td>-</td>
                        <td></td>
                    </tr>
                </tbody>
            </table>
            <div class="pagination">共 2 条 第 1/1 页</div>
        </body>
        </html>
        "#;

        let list = parse_info_meeting_room_list_html(html).expect("parse meeting rooms");
        assert_eq!(list.total, Some(2));
        assert_eq!(list.page, Some(1));
        assert_eq!(list.total_pages, Some(1));
        assert_eq!(list.rooms.len(), 2);

        let r0 = &list.rooms[0];
        assert_eq!(r0.room_id.as_deref(), Some("HYS001"));
        assert_eq!(r0.name, "甲所第一会议室");
        assert_eq!(r0.building_or_location.as_deref(), Some("甲所二层201"));
        assert_eq!(r0.department.as_deref(), Some("校长办公室"));
        assert_eq!(r0.capacity, Some(40));
        assert_eq!(r0.equipment, vec!["投影仪", "音响", "视频会议"]);
        assert_eq!(r0.status.as_deref(), Some("可预订"));
        assert_eq!(r0.contact.as_deref(), Some("62781234"));
        assert_eq!(r0.remark.as_deref(), Some("需提前一天申请"));
        assert_eq!(
            r0.detail_url.as_deref(),
            Some("/f/info/hysyd_fg/hysyd_hysb/detail?hysid=HYS001")
        );

        let r1 = &list.rooms[1];
        assert_eq!(r1.room_id.as_deref(), Some("HYS002"));
        assert_eq!(r1.capacity, Some(25));
        assert!(r1.equipment.is_empty());
        assert_eq!(r1.contact, None);
    }

    #[test]
    fn parse_meeting_room_cards_extracts_items() {
        let html = r#"
        <html><body>
            <div class="hys-item" data-hysid="CARD_10">
                <h3 class="hys-name"><a href="/f/info/hysyd_fg/hysyd_hysb/view?hysid=CARD_10">蒙民伟楼多功能厅</a></h3>
                <p>地点：蒙民伟楼301 所属单位：艺术教育中心 容纳人数：120人 设备：投影、音响 状态：开放</p>
            </div>
        </body></html>
        "#;

        let list = parse_info_meeting_room_list_html(html).expect("parse cards");
        assert_eq!(list.rooms.len(), 1);
        assert_eq!(list.rooms[0].room_id.as_deref(), Some("CARD_10"));
        assert_eq!(list.rooms[0].name, "蒙民伟楼多功能厅");
        assert_eq!(
            list.rooms[0].building_or_location.as_deref(),
            Some("蒙民伟楼301")
        );
        assert_eq!(list.rooms[0].capacity, Some(120));
        assert_eq!(list.rooms[0].equipment, vec!["投影", "音响"]);
    }

    #[test]
    fn parse_meeting_room_handles_empty_and_session_expired() {
        let empty_html = r#"<html><body><div>暂无会议室数据</div></body></html>"#;
        let list = parse_info_meeting_room_list_html(empty_html).expect("empty state");
        assert!(list.rooms.is_empty());
        assert_eq!(list.total, Some(0));

        assert!(matches!(
            parse_info_meeting_room_list_html("   "),
            Err(InfoMeetingRoomError::EmptyBody)
        ));
        assert!(matches!(
            parse_info_meeting_room_list_html("<html><body>请先登录</body></html>"),
            Err(InfoMeetingRoomError::SessionExpired)
        ));
    }
}
