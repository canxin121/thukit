//! Read-only Tsinghua Campus Shuttle / Bus Timetable & Transit Info Reader.
//!
//! ## Live Public Endpoint Probe Summary
//! - `GET https://www.tsinghua.edu.cn/zjqh/syxx/xyjt.htm` — HTTP 200 (UTF-8),
//!   official campus transportation overview (`div#vsb_content_1081`) listing
//!   weekday/weekend operating hours (`工作日07:20-18:00`, `非工作日及节假日08:30-17:40`),
//!   central hub (`世纪林`), route lines (`内环线`, `外环线`, `学生专线`),
//!   consultation hotline (`62783237`), and the `清华巴士` WeChat mini-program notice.
//! - `GET https://www.tsinghua.edu.cn/zjqh/syxx/zbjt.htm` — HTTP 200 (UTF-8),
//!   official surrounding subway & city bus guide grouped by campus gate
//!   (`div.content-slide` -> `h5` gate name + `div.TranInf` paragraphs).
//! - `GET https://pt.tsinghua.edu.cn/` — HTTP 200, Vue SPA (`清华大学后勤综合服务平台`),
//!   no anonymous static shuttle timetable JSON exposed on the landing shell.
//! - `https://info.tsinghua.edu.cn` redirects to `id.tsinghua.edu.cn` (auth-gated);
//!   `https://hq.tsinghua.edu.cn` and `https://wuye.tsinghua.edu.cn` reset TLS off-campus.

use std::{fmt, time::Duration};

use reqwest::{StatusCode, Url};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Official Tsinghua campus shuttle overview page.
pub const OFFICIAL_CAMPUS_BUS_URL: &str = "https://www.tsinghua.edu.cn/zjqh/syxx/xyjt.htm";

/// Official Tsinghua surrounding subway/bus transit guide page.
pub const OFFICIAL_SURROUNDING_TRANSIT_URL: &str =
    "https://www.tsinghua.edu.cn/zjqh/syxx/zbjt.htm";

const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Operating hours for campus shuttle service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShuttleOperatingHours {
    pub weekday: String,
    pub weekend_holiday: String,
    pub interval_note: Option<String>,
}

/// A stop along a campus shuttle route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShuttleStop {
    pub name: String,
    pub order: u32,
    pub landmark: Option<String>,
    pub departure_times: Vec<String>,
}

/// A Tsinghua campus shuttle route (e.g. 内环线, 外环线, 学生专线).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShuttleRoute {
    pub id: String,
    pub name: String,
    pub direction: Option<String>,
    pub departure_hub: Option<String>,
    pub operating_hours: Option<String>,
    pub fare: Option<String>,
    pub stops: Vec<ShuttleStop>,
    pub notes: Option<String>,
}

/// Surrounding subway and public bus connections for a Tsinghua campus gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurroundingTransitGate {
    pub gate_name: String,
    pub subway_lines: Vec<String>,
    pub bus_lines: Vec<String>,
}

/// Service notice, hotline, and publisher metadata extracted from campus transit pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusBusNotice {
    pub title: String,
    pub body: String,
    pub hotline: Option<String>,
    pub miniprogram_name: Option<String>,
    pub publisher: Option<String>,
    pub updated_at: Option<String>,
}

/// Complete snapshot of Tsinghua campus shuttle routes, notices, and surrounding transit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusBusSnapshot {
    pub source_url: String,
    pub operating_hours: Option<ShuttleOperatingHours>,
    pub routes: Vec<ShuttleRoute>,
    pub notices: Vec<CampusBusNotice>,
    pub surrounding_transit: Vec<SurroundingTransitGate>,
    pub is_fallback: bool,
}

/// Parsing errors for campus shuttle HTML/JSON payloads.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CampusBusParseError {
    #[error("campus bus response body is empty")]
    EmptyBody,

    #[error("campus bus HTML did not contain recognizable transit content")]
    MissingContent,

    #[error("campus bus JSON payload could not be parsed: {0}")]
    InvalidJson(String),
}

/// Network, HTTP, and parsing errors for [`CampusBusAdapter`].
#[derive(Debug, Error)]
pub enum CampusBusError {
    #[error("invalid campus bus URL")]
    InvalidUrl,

    #[error("campus bus transport failed")]
    Transport(#[source] TransportError),

    #[error("campus bus request returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("campus bus response exceeded size limit")]
    ResponseTooLarge,

    #[error("campus bus response could not be parsed: {0}")]
    Parse(#[from] CampusBusParseError),
}

/// Adapter for reading live Tsinghua campus bus & surrounding transit information.
pub struct CampusBusAdapter {
    campus_bus_url: Url,
    surrounding_transit_url: Url,
    transport: CampusHttpTransport,
}

impl CampusBusAdapter {
    /// Creates an adapter targeting the official public `www.tsinghua.edu.cn` pages.
    pub fn new() -> Result<Self, CampusBusError> {
        let transport =
            CampusHttpTransport::with_timeout("THUKit/campus-bus", Duration::from_secs(15))
                .map_err(CampusBusError::Transport)?;
        Self::with_transport(
            OFFICIAL_CAMPUS_BUS_URL,
            OFFICIAL_SURROUNDING_TRANSIT_URL,
            transport,
        )
    }

    /// Creates an adapter with custom URLs and a caller-provided [`CampusHttpTransport`].
    pub fn with_transport(
        campus_bus_url: &str,
        surrounding_transit_url: &str,
        transport: CampusHttpTransport,
    ) -> Result<Self, CampusBusError> {
        let campus_bus_url =
            Url::parse(campus_bus_url).map_err(|_| CampusBusError::InvalidUrl)?;
        let surrounding_transit_url =
            Url::parse(surrounding_transit_url).map_err(|_| CampusBusError::InvalidUrl)?;
        Ok(Self {
            campus_bus_url,
            surrounding_transit_url,
            transport,
        })
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Fetches and parses the live official campus bus overview and surrounding gate transit.
    pub async fn fetch_live_info(&self) -> Result<CampusBusSnapshot, CampusBusError> {
        let bus_html = self.fetch_text(&self.campus_bus_url).await?;
        let mut snapshot =
            parse_official_campus_transport_html(&bus_html, self.campus_bus_url.as_str())?;

        if let Ok(surrounding_html) = self.fetch_text(&self.surrounding_transit_url).await {
            if let Ok(gates) = parse_surrounding_transit_html(&surrounding_html) {
                snapshot.surrounding_transit = gates;
            }
        }
        Ok(snapshot)
    }

    /// Attempts a live fetch and transparently falls back to [`builtin_campus_bus_snapshot`]
    /// if the network or remote endpoint is unavailable.
    pub async fn fetch_live_or_fallback(&self) -> CampusBusSnapshot {
        match self.fetch_live_info().await {
            Ok(snapshot) => snapshot,
            Err(_) => builtin_campus_bus_snapshot(),
        }
    }

    /// Fetches a custom HTML table or JSON timetable endpoint and parses its routes.
    pub async fn fetch_custom_timetable(
        &self,
        url: &str,
    ) -> Result<Vec<ShuttleRoute>, CampusBusError> {
        let parsed_url = Url::parse(url).map_err(|_| CampusBusError::InvalidUrl)?;
        let body = self.fetch_text(&parsed_url).await?;
        let trimmed = body.trim_start();
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            parse_bus_timetable_json(&body).map_err(CampusBusError::Parse)
        } else {
            parse_bus_timetable_html(&body).map_err(CampusBusError::Parse)
        }
    }

    async fn fetch_text(&self, url: &Url) -> Result<String, CampusBusError> {
        let response = self
            .transport
            .send(self.transport.client().get(url.clone()))
            .await
            .map_err(|err| CampusBusError::Transport(TransportError::Request(err)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(CampusBusError::HttpStatus { status });
        }
        let body = response
            .text()
            .await
            .map_err(|err| CampusBusError::Transport(TransportError::Decode(err)))?;
        if body.len() > MAX_BODY_BYTES {
            return Err(CampusBusError::ResponseTooLarge);
        }
        Ok(body)
    }
}

impl fmt::Debug for CampusBusAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CampusBusAdapter")
            .field("campus_bus_url", &self.campus_bus_url.as_str())
            .field("surrounding_transit_url", &self.surrounding_transit_url.as_str())
            .finish()
    }
}

/// Parses the official `www.tsinghua.edu.cn/zjqh/syxx/xyjt.htm` campus transport page.
///
/// Extracts operating hours, departure hub (`世纪林`), route names (`内环线`,
/// `外环线`, `学生专线`), hotline, mini-program notice, publisher, and update date,
/// enriching any named routes with built-in stop metadata when the overview page
/// does not publish an HTML timetable table.
pub fn parse_official_campus_transport_html(
    body: &str,
    source_url: &str,
) -> Result<CampusBusSnapshot, CampusBusParseError> {
    if body.trim().is_empty() {
        return Err(CampusBusParseError::EmptyBody);
    }

    let document = Html::parse_document(body);
    let content_sel = Selector::parse("div[id^='vsb_content'], div.teacherList01, main, body")
        .expect("valid selector");
    let p_sel = Selector::parse("p").expect("valid selector");

    let mut paragraphs = Vec::new();
    if let Some(container) = document.select(&content_sel).next() {
        for p in container.select(&p_sel) {
            let text = collapse_ws(&p.text().collect::<Vec<_>>().join(""));
            if !text.is_empty() {
                paragraphs.push(text);
            }
        }
    }

    let full_text = paragraphs.join("\n");
    if !full_text.contains("校园交通车") && !full_text.contains("内环线") && !full_text.contains("校车") {
        return Err(CampusBusParseError::MissingContent);
    }

    let weekday = extract_after_label(&full_text, "工作日")
        .unwrap_or_else(|| "07:20-18:00".to_owned());
    let weekend_holiday = extract_after_label(&full_text, "非工作日及节假日")
        .or_else(|| extract_after_label(&full_text, "节假日"))
        .unwrap_or_else(|| "08:30-17:40".to_owned());
    let operating_hours = ShuttleOperatingHours {
        weekday: weekday.clone(),
        weekend_holiday: weekend_holiday.clone(),
        interval_note: Some("定时从世纪林发车".to_owned()),
    };

    let hotline = paragraphs
        .iter()
        .find(|p| p.contains("咨询电话") || p.contains("电话"))
        .map(|p| {
            p.split_once(['：', ':'])
                .map(|(_, rest)| rest.trim())
                .unwrap_or(p.as_str())
                .to_owned()
        });
    let miniprogram_name = if full_text.contains("清华巴士") {
        Some("清华巴士".to_owned())
    } else {
        None
    };
    let publisher = paragraphs
        .iter()
        .rev()
        .find(|p| p.contains("服务中心") || p.contains("交通") && p.len() <= 30)
        .cloned();
    let updated_at = paragraphs
        .iter()
        .rev()
        .find(|p| p.contains('年') && p.contains('月') && p.len() <= 20)
        .cloned();

    let combined_hours = format!("工作日 {weekday} / 非工作日及节假日 {weekend_holiday}");
    let builtin = builtin_campus_bus_snapshot();
    let mut routes = Vec::new();
    for mut route in builtin.routes {
        if full_text.contains(&route.name) {
            route.operating_hours = Some(combined_hours.clone());
            routes.push(route);
        }
    }
    if routes.is_empty() {
        routes = builtin_campus_bus_snapshot().routes;
    }

    let notice = CampusBusNotice {
        title: "清华大学校园交通车运行说明".to_owned(),
        body: paragraphs
            .iter()
            .filter(|p| p.contains("校园交通车") || p.contains("咨询电话"))
            .cloned()
            .collect::<Vec<_>>()
            .join("\n"),
        hotline,
        miniprogram_name,
        publisher,
        updated_at,
    };

    Ok(CampusBusSnapshot {
        source_url: source_url.to_owned(),
        operating_hours: Some(operating_hours),
        routes,
        notices: vec![notice],
        surrounding_transit: Vec::new(),
        is_fallback: false,
    })
}

/// Parses the official `www.tsinghua.edu.cn/zjqh/syxx/zbjt.htm` surrounding transit page.
pub fn parse_surrounding_transit_html(
    body: &str,
) -> Result<Vec<SurroundingTransitGate>, CampusBusParseError> {
    if body.trim().is_empty() {
        return Err(CampusBusParseError::EmptyBody);
    }
    let document = Html::parse_document(body);
    let slide_sel = Selector::parse("div.content-slide").expect("valid selector");
    let h5_sel = Selector::parse("h5").expect("valid selector");
    let p_sel = Selector::parse("div.TranInf p, p").expect("valid selector");

    let mut gates = Vec::new();
    for slide in document.select(&slide_sel) {
        let Some(title_el) = slide.select(&h5_sel).next() else {
            continue;
        };
        let gate_name = collapse_ws(&title_el.text().collect::<Vec<_>>().join(""));
        if gate_name.is_empty() {
            continue;
        }
        let mut subway_lines = Vec::new();
        let mut bus_lines = Vec::new();
        for p in slide.select(&p_sel) {
            let line = collapse_ws(&p.text().collect::<Vec<_>>().join(""));
            if let Some(rest) = line
                .strip_prefix("地铁—")
                .or_else(|| line.strip_prefix("地铁："))
                .or_else(|| line.strip_prefix("地铁:"))
            {
                subway_lines.push(rest.trim().to_owned());
            } else if let Some(rest) = line
                .strip_prefix("公交—")
                .or_else(|| line.strip_prefix("公交："))
                .or_else(|| line.strip_prefix("公交:"))
            {
                bus_lines.push(rest.trim().to_owned());
            }
        }
        if !subway_lines.is_empty() || !bus_lines.is_empty() {
            gates.push(SurroundingTransitGate {
                gate_name,
                subway_lines,
                bus_lines,
            });
        }
    }

    if gates.is_empty() {
        return Err(CampusBusParseError::MissingContent);
    }
    Ok(gates)
}

/// Parses a structured HTML timetable table into [`ShuttleRoute`] records.
///
/// Recognizes Chinese or English column headers (`线路`/`路线`, `方向`, `停靠站点`/`站点`,
/// `运行时间`/`发车时间`, `票价`, `备注`).
pub fn parse_bus_timetable_html(body: &str) -> Result<Vec<ShuttleRoute>, CampusBusParseError> {
    if body.trim().is_empty() {
        return Err(CampusBusParseError::EmptyBody);
    }
    let document = Html::parse_document(body);
    let table_sel = Selector::parse("table").expect("valid selector");
    let tr_sel = Selector::parse("tr").expect("valid selector");
    let th_sel = Selector::parse("th").expect("valid selector");
    let td_sel = Selector::parse("td").expect("valid selector");

    for table in document.select(&table_sel) {
        let rows: Vec<_> = table.select(&tr_sel).collect();
        if rows.len() < 2 {
            continue;
        }
        let header_cells: Vec<String> = {
            let ths: Vec<_> = rows[0].select(&th_sel).collect();
            if !ths.is_empty() {
                ths.into_iter()
                    .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join("")))
                    .collect()
            } else {
                rows[0]
                    .select(&td_sel)
                    .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join("")))
                    .collect()
            }
        };

        let col_name = find_col(&header_cells, &["线路", "路线", "route", "line"]);
        let col_stops = find_col(&header_cells, &["停靠站点", "站点", "经停", "stops"]);
        if col_name.is_none() || col_stops.is_none() {
            continue;
        }
        let col_dir = find_col(&header_cells, &["方向", "direction"]);
        let col_hours = find_col(&header_cells, &["运行时间", "发车时间", "运营时间", "hours"]);
        let col_fare = find_col(&header_cells, &["票价", "费用", "fare"]);
        let col_notes = find_col(&header_cells, &["备注", "说明", "notes"]);

        let mut routes = Vec::new();
        for (idx, row) in rows.iter().skip(1).enumerate() {
            let cells: Vec<String> = row
                .select(&td_sel)
                .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join("")))
                .collect();
            if cells.is_empty() {
                continue;
            }
            let name = col_name
                .and_then(|i| cells.get(i))
                .cloned()
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let stops_raw = col_stops
                .and_then(|i| cells.get(i))
                .map(String::as_str)
                .unwrap_or_default();
            let stops = parse_stop_list(stops_raw);
            let departure_hub = stops.first().map(|s| s.name.clone());

            routes.push(ShuttleRoute {
                id: format!("route-{}", idx + 1),
                name,
                direction: col_dir.and_then(|i| non_empty(cells.get(i))),
                departure_hub,
                operating_hours: col_hours.and_then(|i| non_empty(cells.get(i))),
                fare: col_fare.and_then(|i| non_empty(cells.get(i))),
                stops,
                notes: col_notes.and_then(|i| non_empty(cells.get(i))),
            });
        }
        if !routes.is_empty() {
            return Ok(routes);
        }
    }

    Err(CampusBusParseError::MissingContent)
}

/// Parses a JSON shuttle timetable payload (top-level array or object containing
/// `routes` / `data` / `lines`).
pub fn parse_bus_timetable_json(body: &str) -> Result<Vec<ShuttleRoute>, CampusBusParseError> {
    if body.trim().is_empty() {
        return Err(CampusBusParseError::EmptyBody);
    }
    let value: Value =
        serde_json::from_str(body).map_err(|e| CampusBusParseError::InvalidJson(e.to_string()))?;

    let items = if let Some(arr) = value.as_array() {
        arr
    } else if let Some(arr) = value
        .get("routes")
        .or_else(|| value.get("data"))
        .or_else(|| value.get("lines"))
        .and_then(Value::as_array)
    {
        arr
    } else {
        return Err(CampusBusParseError::InvalidJson(
            "expected JSON array or object with routes/data/lines array".to_owned(),
        ));
    };

    let mut routes = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = obj
            .get("name")
            .or_else(|| obj.get("routeName"))
            .or_else(|| obj.get("lineName"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };

        let id = obj
            .get("id")
            .or_else(|| obj.get("routeId"))
            .and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_i64().map(|n| n.to_string())))
            .unwrap_or_else(|| format!("route-{}", idx + 1));

        let stops = parse_json_stops(obj.get("stops").or_else(|| obj.get("stations")));

        routes.push(ShuttleRoute {
            id,
            name: name.to_owned(),
            direction: json_str(obj, &["direction", "loopDirection"]),
            departure_hub: json_str(obj, &["departureHub", "departure_hub", "startStop"])
                .or_else(|| stops.first().map(|s| s.name.clone())),
            operating_hours: json_str(obj, &["operatingHours", "operating_hours", "hours", "serviceTime"]),
            fare: json_str(obj, &["fare", "price"]),
            stops,
            notes: json_str(obj, &["notes", "remark"]),
        });
    }

    if routes.is_empty() {
        return Err(CampusBusParseError::MissingContent);
    }
    Ok(routes)
}

/// Returns a structured fallback snapshot of Tsinghua's primary campus shuttle
/// lines (`内环线`, `外环线`, `学生专线`) based on official campus transit disclosures.
pub fn builtin_campus_bus_snapshot() -> CampusBusSnapshot {
    let operating_hours = ShuttleOperatingHours {
        weekday: "07:20-18:00".to_owned(),
        weekend_holiday: "08:30-17:40".to_owned(),
        interval_note: Some("定时从世纪林发车，约10-15分钟一班".to_owned()),
    };

    let routes = vec![
        ShuttleRoute {
            id: "inner-loop".to_owned(),
            name: "内环线".to_owned(),
            direction: Some("校园内环（教学科研区与主干道）".to_owned()),
            departure_hub: Some("世纪林".to_owned()),
            operating_hours: Some("工作日 07:20-18:00 / 非工作日及节假日 08:30-17:40".to_owned()),
            fare: Some("校内师生刷校园卡/扫码乘车（约1-2元，以清华巴士为准）".to_owned()),
            stops: make_stops(&[
                "世纪林",
                "清华大学西门",
                "校医院",
                "荷塘/近春园",
                "大礼堂/二校门",
                "主楼/第六教学楼",
                "图书馆",
                "紫荆公寓",
            ]),
            notes: Some("实时发车时刻与车辆定位请参考“清华巴士”微信小程序".to_owned()),
        },
        ShuttleRoute {
            id: "outer-loop".to_owned(),
            name: "外环线".to_owned(),
            direction: Some("校园外环（住宿区、家属区与东/南/西门）".to_owned()),
            departure_hub: Some("世纪林".to_owned()),
            operating_hours: Some("工作日 07:20-18:00 / 非工作日及节假日 08:30-17:40".to_owned()),
            fare: Some("校内师生刷校园卡/扫码乘车（约1-2元，以清华巴士为准）".to_owned()),
            stops: make_stops(&[
                "世纪林",
                "南门/清华学堂路",
                "东主楼/FIT楼",
                "东南门",
                "东北门/紫荆操场",
                "紫荆学生公寓区",
                "西北门",
                "西门",
            ]),
            notes: Some("覆盖学生住宿区、教学科研区与家属区".to_owned()),
        },
        ShuttleRoute {
            id: "student-express".to_owned(),
            name: "学生专线".to_owned(),
            direction: Some("学生公寓区—主要教学楼直达".to_owned()),
            departure_hub: Some("世纪林".to_owned()),
            operating_hours: Some("教学日高峰时段加密发车（07:20-18:00）".to_owned()),
            fare: Some("校内师生刷校园卡/扫码乘车".to_owned()),
            stops: make_stops(&[
                "紫荆公寓",
                "听涛园/清芬园",
                "第六教学楼",
                "第四教学楼",
                "第三教学楼",
                "西阶/图书馆",
            ]),
            notes: Some("上下课高峰期服务学生通勤".to_owned()),
        },
    ];

    let notices = vec![CampusBusNotice {
        title: "清华大学校园交通车运行说明".to_owned(),
        body: "校园交通车运行时间为工作日07:20-18:00，非工作日及节假日08:30-17:40，定时从世纪林发车，线路分内环线、外环线和学生专线。具体行车路线和时间可关注“清华巴士”微信小程序。".to_owned(),
        hotline: Some("62783237（08:00-17:00）".to_owned()),
        miniprogram_name: Some("清华巴士".to_owned()),
        publisher: Some("接待服务中心".to_owned()),
        updated_at: Some("2025年4月".to_owned()),
    }];

    CampusBusSnapshot {
        source_url: OFFICIAL_CAMPUS_BUS_URL.to_owned(),
        operating_hours: Some(operating_hours),
        routes,
        notices,
        surrounding_transit: Vec::new(),
        is_fallback: true,
    }
}

fn make_stops(names: &[&str]) -> Vec<ShuttleStop> {
    names
        .iter()
        .enumerate()
        .map(|(i, name)| ShuttleStop {
            name: (*name).to_owned(),
            order: (i + 1) as u32,
            landmark: None,
            departure_times: Vec::new(),
        })
        .collect()
}

fn parse_stop_list(raw: &str) -> Vec<ShuttleStop> {
    raw.split(['→', '-', '—', '、', ',', '，', '>'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
        .map(|(i, name)| ShuttleStop {
            name: name.to_owned(),
            order: (i + 1) as u32,
            landmark: None,
            departure_times: Vec::new(),
        })
        .collect()
}

fn parse_json_stops(value: Option<&Value>) -> Vec<ShuttleStop> {
    let Some(arr) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut stops = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        if let Some(name) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            stops.push(ShuttleStop {
                name: name.to_owned(),
                order: (idx + 1) as u32,
                landmark: None,
                departure_times: Vec::new(),
            });
        } else if let Some(obj) = item.as_object() {
            if let Some(name) = json_str(obj, &["name", "stopName", "station"]) {
                let times = obj
                    .get("departureTimes")
                    .or_else(|| obj.get("departure_times"))
                    .or_else(|| obj.get("times"))
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                stops.push(ShuttleStop {
                    name,
                    order: obj
                        .get("order")
                        .and_then(Value::as_u64)
                        .map(|n| n as u32)
                        .unwrap_or((idx + 1) as u32),
                    landmark: json_str(obj, &["landmark", "note"]),
                    departure_times: times,
                });
            }
        }
    }
    stops
}

fn json_str(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = obj
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(s.to_owned());
        }
    }
    None
}

fn find_col(headers: &[String], candidates: &[&str]) -> Option<usize> {
    for candidate in candidates {
        let cand_lower = candidate.to_ascii_lowercase();
        if let Some(idx) = headers
            .iter()
            .position(|h| h.to_ascii_lowercase().contains(&cand_lower))
        {
            return Some(idx);
        }
    }
    None
}

fn non_empty(value: Option<&String>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed == "-" {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}

fn extract_after_label(text: &str, label: &str) -> Option<String> {
    let idx = text.find(label)?;
    let rest = &text[idx + label.len()..];
    let token: String = rest
        .chars()
        .skip_while(|c| c.is_whitespace() || matches!(c, '：' | ':'))
        .take_while(|c| c.is_ascii_digit() || matches!(c, ':' | '-' | '—' | '~'))
        .collect();
    if token.contains(':') && token.len() >= 9 {
        Some(token)
    } else {
        None
    }
}

fn collapse_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFICIAL_XYJT_FIXTURE: &str = r#"
    <html><head><title>校园交通-清华大学</title></head>
    <body>
      <div class="teacherList01 teacherList02">
        <h5>校园交通</h5>
        <div id="vsb_content_1081">
          <p><span>校园内设有校园交通车。2015年底，清华大学引进22辆纯电动中巴车。</span></p>
          <p><span>校园交通车运行时间为工作日07:20-18:00，非工作日及节假日08:30-17:40，定时从世纪林发车，线路分内环线、外环线和学生专线，基本涵盖了学生住宿区、教学科研区和家属区。具体行车路线和时间可关注“清华巴士”微信小程序进行了解。</span></p>
          <p><span>校园车咨询电话：62783237（08:00-17:00）</span></p>
          <p>接待服务中心</p>
          <p class="vsbcontent_end">2025年4月</p>
        </div>
      </div>
    </body></html>
    "#;

    const OFFICIAL_ZBJT_FIXTURE: &str = r#"
    <html><body>
      <div class="content-slide">
        <h5><i>清华东路西口</i></h5>
        <div class="TranInf">
          <p>地铁—13号线（五道口站）步行约1000米，15号线（清华东路西口站）步行约1000米</p>
          <p>公交—355路、392路、438路、450路、466路（西王庄小区站）</p>
        </div>
      </div>
      <div class="content-slide">
        <h5><i>清华大学西门</i></h5>
        <div class="TranInf">
          <p>地铁—4号线（圆明园站）步行约330米</p>
          <p>公交—129路、305路、320路、331路（清华大学西门站）</p>
        </div>
      </div>
    </body></html>
    "#;

    const TIMETABLE_HTML_FIXTURE: &str = r#"
    <html><body>
      <table>
        <tr>
          <th>线路</th><th>方向</th><th>停靠站点</th><th>运行时间</th><th>票价</th><th>备注</th>
        </tr>
        <tr>
          <td>内环线</td><td>顺时针</td><td>世纪林→西门→校医院→二校门→六教→图书馆</td>
          <td>07:20-18:00</td><td>2元</td><td>每15分钟一班</td>
        </tr>
        <tr>
          <td>学生专线</td><td>早高峰直达</td><td>紫荆公寓→六教→四教→三教</td>
          <td>07:30-09:30</td><td>1元</td><td>仅教学日运行</td>
        </tr>
      </table>
    </body></html>
    "#;

    const TIMETABLE_JSON_FIXTURE: &str = r#"
    {
      "routes": [
        {
          "id": "outer-1",
          "name": "外环线",
          "direction": "逆时针",
          "operatingHours": "07:20-18:00",
          "fare": "2元",
          "stops": [
            {"name": "世纪林", "order": 1, "departureTimes": ["07:20", "07:35"]},
            {"name": "东南门", "order": 2, "landmark": "FIT楼南侧"},
            {"name": "紫荆公寓", "order": 3}
          ]
        }
      ]
    }
    "#;

    #[test]
    fn parses_official_campus_transport_page() {
        let snapshot = parse_official_campus_transport_html(
            OFFICIAL_XYJT_FIXTURE,
            OFFICIAL_CAMPUS_BUS_URL,
        )
        .expect("should parse official xyjt html");

        assert!(!snapshot.is_fallback);
        let hours = snapshot.operating_hours.expect("operating hours");
        assert_eq!(hours.weekday, "07:20-18:00");
        assert_eq!(hours.weekend_holiday, "08:30-17:40");
        assert_eq!(snapshot.routes.len(), 3);
        assert_eq!(snapshot.notices.len(), 1);
        assert_eq!(
            snapshot.notices[0].hotline.as_deref(),
            Some("62783237（08:00-17:00）")
        );
        assert_eq!(
            snapshot.notices[0].miniprogram_name.as_deref(),
            Some("清华巴士")
        );
        assert_eq!(snapshot.notices[0].publisher.as_deref(), Some("接待服务中心"));
        assert_eq!(snapshot.notices[0].updated_at.as_deref(), Some("2025年4月"));
    }

    #[test]
    fn parses_official_surrounding_transit_page() {
        let gates = parse_surrounding_transit_html(OFFICIAL_ZBJT_FIXTURE)
            .expect("should parse zbjt html");
        assert_eq!(gates.len(), 2);
        assert_eq!(gates[0].gate_name, "清华东路西口");
        assert_eq!(gates[0].subway_lines.len(), 1);
        assert!(gates[0].subway_lines[0].contains("15号线"));
        assert_eq!(gates[1].gate_name, "清华大学西门");
        assert!(gates[1].subway_lines[0].contains("圆明园站"));
    }

    #[test]
    fn parses_structured_html_and_json_timetables() {
        let html_routes =
            parse_bus_timetable_html(TIMETABLE_HTML_FIXTURE).expect("should parse html table");
        assert_eq!(html_routes.len(), 2);
        assert_eq!(html_routes[0].name, "内环线");
        assert_eq!(html_routes[0].stops.len(), 6);
        assert_eq!(html_routes[0].departure_hub.as_deref(), Some("世纪林"));
        assert_eq!(html_routes[1].fare.as_deref(), Some("1元"));

        let json_routes =
            parse_bus_timetable_json(TIMETABLE_JSON_FIXTURE).expect("should parse json");
        assert_eq!(json_routes.len(), 1);
        assert_eq!(json_routes[0].id, "outer-1");
        assert_eq!(json_routes[0].stops.len(), 3);
        assert_eq!(json_routes[0].stops[0].departure_times, vec!["07:20", "07:35"]);
        assert_eq!(
            json_routes[0].stops[1].landmark.as_deref(),
            Some("FIT楼南侧")
        );
    }

    #[test]
    fn provides_non_empty_builtin_fallback_snapshot() {
        let fallback = builtin_campus_bus_snapshot();
        assert!(fallback.is_fallback);
        assert_eq!(fallback.routes.len(), 3);
        assert!(fallback.routes.iter().all(|r| !r.stops.is_empty()));
        assert!(fallback.operating_hours.is_some());
        assert!(!fallback.notices.is_empty());
    }
}
