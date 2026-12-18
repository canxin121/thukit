//! Read-only adapter for Tsinghua Student Career Development Center
//! (`https://career.tsinghua.edu.cn/` / `https://career.cic.tsinghua.edu.cn/`).
//!
//! Verified live public endpoints:
//! - `GET https://career.cic.tsinghua.edu.cn/xsglxt/b/jyxt/anony/jrqzph?callback=<cb>`
//!   — JSONP calendar index of campus recruitment talks and fairs (`qsrq`, `zphmc`).
//! - `GET https://career.cic.tsinghua.edu.cn/xsglxt/b/jyxt/anony/queryTodayHdList?rq=YYYYMMDD&callback=<cb>`
//!   — JSONP daily schedule of recruitment talks/fairs with start/end time, venue,
//!   category (`专场` / `日历` / 大中型), live flag, and detail URL IDs.
//! - `GET` / `POST https://career.cic.tsinghua.edu.cn/xsglxt/f/jyxt/anony/xxfb`
//!   — HTML job & internship board supporting pagination (`pgno`) and form filters
//!   (`zwmc` position keyword, `dwmc` employer, `gzdqmc` location, `zwxz` `"实习"`/`"全职"`,
//!   `xlyq` degree).

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError, parse_jsonp};

/// Default origin for the Tsinghua Career system backend (`career.cic.tsinghua.edu.cn`).
pub const DEFAULT_CAREER_BASE_URL: &str = "https://career.cic.tsinghua.edu.cn";

/// JSONP endpoint returning the full campus recruitment talk calendar index.
pub const CAREER_TALK_CALENDAR_PATH: &str = "/xsglxt/b/jyxt/anony/jrqzph";

/// JSONP endpoint returning detailed recruitment talks/events for a single `YYYYMMDD` date.
pub const CAREER_DAILY_TALKS_PATH: &str = "/xsglxt/b/jyxt/anony/queryTodayHdList";

/// HTML job and internship listing / search endpoint.
pub const CAREER_JOBS_PATH: &str = "/xsglxt/f/jyxt/anony/xxfb";

/// HTML recruitment info tabs endpoint embedded by INFO portal.
pub const CAREER_JOB_TABS_PATH: &str = "/xsglxt/f/jyxt/anony/infoZpxxTabs";

/// HTML job posting detail page endpoint (`?zpxxid={zpxxid}`).
pub const CAREER_JOB_DETAIL_PATH: &str = "/xsglxt/f/jyxt/anony/showZwxx";

/// Detail path for 专场 (dedicated campus talk) items.
const CAREER_SPECIAL_TALK_DETAIL_PREFIX: &str = "/xsglxt/f/jyxt/anony/gotoZpxxList?id=";

/// Detail path for 大中型 (large/medium job fair) items.
const CAREER_FAIR_DETAIL_PREFIX: &str = "/xsglxt/f/jyxt/anony/dzxDetails?zphid=";

/// Default JSONP callback identifier used for anonymous career endpoints.
const JSONP_CALLBACK: &str = "thukit_career_cb";

/// A campus recruitment talk (宣讲会) or job fair entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerTalk {
    pub id: Option<String>,
    pub title: String,
    pub date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub time_slot: Option<String>,
    pub venue: Option<String>,
    pub category: Option<String>,
    pub is_live: bool,
    pub detail_url: Option<String>,
}

/// An internship or full-time recruitment posting from `xxfb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerJob {
    pub id: String,
    pub title: String,
    pub employer: Option<String>,
    pub publish_date: String,
    pub scope: Option<String>,
    pub detail_url: String,
}

/// A recruitment posting entry returned by `/xsglxt/f/jyxt/anony/infoZpxxTabs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerJobTabItem {
    pub zpxxid: String,
    pub title: String,
    pub date: String,
    pub category: Option<String>,
    pub detail_url: String,
}

/// Full recruitment posting details returned by `/xsglxt/f/jyxt/anony/showZwxx?zpxxid={zpxxid}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerJobDetail {
    pub zpxxid: String,
    pub title: String,
    pub company: Option<String>,
    pub publish_time: Option<String>,
    pub company_nature: Option<String>,
    pub company_scale: Option<String>,
    pub industry: Option<String>,
    pub job_type: Option<String>,
    pub job_category: Option<String>,
    pub degree: Option<String>,
    pub headcount: Option<String>,
    pub location: Option<String>,
    pub content_text: String,
    pub content_html: String,
    pub detail_url: String,
}

/// Filter parameters for searching `POST /xsglxt/f/jyxt/anony/xxfb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerJobQuery {
    /// Position keyword (`zwmc`).
    pub keyword: Option<String>,
    /// Employer keyword (`dwmc`).
    pub employer: Option<String>,
    /// Work city/region keyword (`gzdqmc`).
    pub location: Option<String>,
    /// Position nature (`zwxz`), e.g. `"实习"` or `"全职"`.
    pub job_type: Option<String>,
    /// Education requirement (`xlyq`).
    pub degree: Option<String>,
    /// 1-indexed page number (`pgno`).
    pub page: u32,
}

impl Default for CareerJobQuery {
    fn default() -> Self {
        Self {
            keyword: None,
            employer: None,
            location: None,
            job_type: None,
            degree: None,
            page: 1,
        }
    }
}

/// Errors produced by [`CareerAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum CareerAdapterError {
    #[error("invalid career query parameter: {0}")]
    InvalidInput(&'static str),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to parse career response: {0}")]
    Parse(String),
}

/// Read-only adapter for Tsinghua Student Career Development Center.
#[derive(Clone)]
pub struct CareerAdapter {
    transport: CampusHttpTransport,
    base_url: String,
}

impl CareerAdapter {
    /// Creates an adapter targeting `https://career.cic.tsinghua.edu.cn`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_url(transport, DEFAULT_CAREER_BASE_URL)
    }

    /// Creates an adapter targeting a custom base URL (useful for testing).
    pub fn with_base_url(transport: CampusHttpTransport, base_url: impl Into<String>) -> Self {
        Self {
            transport,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Fetches the campus recruitment talk calendar index via `jrqzph` (JSONP).
    pub async fn list_talk_calendar(&self) -> Result<Vec<CareerTalk>, CareerAdapterError> {
        let endpoint = format!("{}{}", self.base_url, CAREER_TALK_CALENDAR_PATH);
        let body = self
            .transport
            .get_text_with_query(&endpoint, &[("callback", JSONP_CALLBACK)])
            .await?;
        parse_talk_calendar_jsonp(&body, JSONP_CALLBACK)
    }

    /// Fetches detailed recruitment talks scheduled on `date` (`YYYY-MM-DD` or `YYYYMMDD`)
    /// via `queryTodayHdList` (JSONP).
    pub async fn list_talks_by_date(&self, date: &str) -> Result<Vec<CareerTalk>, CareerAdapterError> {
        let normalized = normalize_yyyymmdd(date)?;
        let endpoint = format!("{}{}", self.base_url, CAREER_DAILY_TALKS_PATH);
        let body = self
            .transport
            .get_text_with_query(
                &endpoint,
                &[
                    ("rq", normalized.as_str()),
                    ("callback", JSONP_CALLBACK),
                ],
            )
            .await?;
        parse_daily_talks_jsonp(&body, JSONP_CALLBACK, &self.base_url)
    }

    /// Fetches one page (1-indexed) of recent recruitment postings from `xxfb`.
    pub async fn list_jobs(&self, page: u32) -> Result<Vec<CareerJob>, CareerAdapterError> {
        self.search_jobs(&CareerJobQuery {
            page,
            ..CareerJobQuery::default()
        })
        .await
    }

    /// Searches recruitment and internship postings via `POST /xsglxt/f/jyxt/anony/xxfb`.
    pub async fn search_jobs(
        &self,
        query: &CareerJobQuery,
    ) -> Result<Vec<CareerJob>, CareerAdapterError> {
        if query.page == 0 {
            return Err(CareerAdapterError::InvalidInput("page must be at least 1"));
        }
        let endpoint = format!("{}{}", self.base_url, CAREER_JOBS_PATH);
        let page_str = query.page.to_string();
        let form = [
            ("flag", ""),
            ("type", ""),
            ("pgno", page_str.as_str()),
            ("zwmc", query.keyword.as_deref().unwrap_or("")),
            ("dwmc", query.employer.as_deref().unwrap_or("")),
            ("gzdqmc", query.location.as_deref().unwrap_or("")),
            ("zwxz", query.job_type.as_deref().unwrap_or("")),
            ("xlyq", query.degree.as_deref().unwrap_or("")),
        ];
        let html = self.transport.post_form(&endpoint, &form).await?;
        parse_jobs_html(&html, &self.base_url)
    }

    /// Fetches structured recruitment list items from `/xsglxt/f/jyxt/anony/infoZpxxTabs`.
    pub async fn fetch_job_post_tabs(&self) -> Result<Vec<CareerJobTabItem>, CareerAdapterError> {
        let endpoint = format!("{}{}", self.base_url, CAREER_JOB_TABS_PATH);
        let body = self.transport.get_text(&endpoint).await?;
        parse_job_post_tabs_html(&body, &self.base_url)
    }

    /// Fetches recruitment posting details from
    /// `/xsglxt/f/jyxt/anony/showZwxx?zpxxid={zpxxid}`.
    pub async fn fetch_job_post_detail(
        &self,
        zpxxid: &str,
    ) -> Result<CareerJobDetail, CareerAdapterError> {
        let trimmed = zpxxid.trim();
        if trimmed.is_empty() {
            return Err(CareerAdapterError::InvalidInput("zpxxid must not be empty"));
        }
        let endpoint = format!("{}{}", self.base_url, CAREER_JOB_DETAIL_PATH);
        let body = self
            .transport
            .get_text_with_query(&endpoint, &[("zpxxid", trimmed)])
            .await?;
        parse_job_post_detail_html(trimmed, &body, &self.base_url)
    }
}

#[derive(Debug, Deserialize)]
struct RawCalendarTalk {
    #[serde(default)]
    qsrq: String,
    #[serde(default)]
    zphmc: String,
}

#[derive(Debug, Deserialize)]
struct RawDailyTalk {
    #[serde(default)]
    zphid: Option<String>,
    #[serde(default)]
    bt: String,
    #[serde(default)]
    rq: String,
    #[serde(default)]
    kssj: Option<String>,
    #[serde(default)]
    jssj: Option<String>,
    #[serde(default)]
    sjd: Option<String>,
    #[serde(default)]
    cdmcqc: Option<String>,
    #[serde(default)]
    fblx: Option<String>,
    #[serde(default)]
    sfzb: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

/// Parses the JSONP response from `/xsglxt/b/jyxt/anony/jrqzph`.
pub fn parse_talk_calendar_jsonp(
    body: &str,
    expected_callback: &str,
) -> Result<Vec<CareerTalk>, CareerAdapterError> {
    let raw: Vec<RawCalendarTalk> = parse_jsonp(body, expected_callback)?;
    Ok(raw
        .into_iter()
        .filter_map(|item| {
            let title = normalize_whitespace(&item.zphmc);
            let date = item.qsrq.trim().to_owned();
            if title.is_empty() || date.is_empty() {
                return None;
            }
            Some(CareerTalk {
                id: None,
                title,
                date,
                start_time: None,
                end_time: None,
                time_slot: None,
                venue: None,
                category: None,
                is_live: false,
                detail_url: None,
            })
        })
        .collect())
}

/// Parses the JSONP response from `/xsglxt/b/jyxt/anony/queryTodayHdList`.
pub fn parse_daily_talks_jsonp(
    body: &str,
    expected_callback: &str,
    base_url: &str,
) -> Result<Vec<CareerTalk>, CareerAdapterError> {
    let raw: Vec<RawDailyTalk> = parse_jsonp(body, expected_callback)?;
    let origin = base_url.trim_end_matches('/');
    Ok(raw
        .into_iter()
        .filter_map(|item| {
            let title = normalize_whitespace(&item.bt);
            if title.is_empty() {
                return None;
            }
            let id = clean_opt(item.zphid);
            let category = clean_opt(item.fblx);
            let explicit_url = clean_opt(item.url);
            let detail_url = match (category.as_deref(), id.as_deref(), explicit_url) {
                (Some("日历"), _, Some(url)) => Some(url),
                (Some("专场"), Some(zphid), _) => {
                    Some(format!("{origin}{CAREER_SPECIAL_TALK_DETAIL_PREFIX}{zphid}"))
                }
                (_, Some(zphid), _) => Some(format!("{origin}{CAREER_FAIR_DETAIL_PREFIX}{zphid}")),
                (_, None, url) => url,
            };
            Some(CareerTalk {
                id,
                title,
                date: format_yyyymmdd_as_iso(&item.rq),
                start_time: clean_opt(item.kssj),
                end_time: clean_opt(item.jssj),
                time_slot: clean_opt(item.sjd),
                venue: clean_opt(item.cdmcqc),
                category,
                is_live: item.sfzb.as_deref().map(str::trim) == Some("是"),
                detail_url,
            })
        })
        .collect())
}

/// Parses the HTML job list returned by `/xsglxt/f/jyxt/anony/xxfb`.
pub fn parse_jobs_html(html: &str, base_url: &str) -> Result<Vec<CareerJob>, CareerAdapterError> {
    let document = Html::parse_document(html);
    let origin = base_url.trim_end_matches('/');

    let li_sel = Selector::parse("li.clearfix").expect("static selector");
    let span_sel = Selector::parse("span").expect("static selector");
    let link_sel = Selector::parse("a[ahref]").expect("static selector");

    let mut jobs = Vec::new();
    for li in document.select(&li_sel) {
        let Some(link) = li.select(&link_sel).next() else {
            continue;
        };
        let Some(ahref) = link.value().attr("ahref") else {
            continue;
        };
        if !ahref.contains("showZwxx") {
            continue;
        }
        let Some(id) = extract_query_param(ahref, "zpxxid") else {
            continue;
        };
        let raw_text = normalize_whitespace(&link.text().collect::<Vec<_>>().join(" "));
        if raw_text.is_empty() {
            continue;
        }
        let (title, employer) = split_title_and_employer(&raw_text);
        let publish_date = li
            .select(&span_sel)
            .next()
            .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
            .unwrap_or_default();
        let scope = link
            .value()
            .attr("fbfw")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        jobs.push(CareerJob {
            id,
            title,
            employer,
            publish_date,
            scope,
            detail_url: resolve_url(origin, ahref),
        });
    }
    Ok(jobs)
}

/// Parses the HTML recruitment tab list returned by `/xsglxt/f/jyxt/anony/infoZpxxTabs`.
pub fn parse_job_post_tabs_html(
    html: &str,
    base_url: &str,
) -> Result<Vec<CareerJobTabItem>, CareerAdapterError> {
    let document = Html::parse_document(html);
    let origin = base_url.trim_end_matches('/');

    // Map tab suffix (e.g. "1" from "subNadTag1") to its display category name.
    let tab_span_sel = Selector::parse("ul#nabTag2 li span[id], ul.nabTag2 li span[id]")
        .expect("static selector");
    let mut tab_categories: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut first_category: Option<String> = None;
    for span in document.select(&tab_span_sel) {
        let label = normalize_whitespace(&span.text().collect::<Vec<_>>().join(" "));
        if label.is_empty() {
            continue;
        }
        if first_category.is_none() {
            first_category = Some(label.clone());
        }
        if let Some(id) = span.value().attr("id") {
            let suffix = id
                .trim_start_matches("subNadTag")
                .trim_start_matches("nadTag")
                .trim();
            if !suffix.is_empty() {
                tab_categories.insert(suffix.to_owned(), label);
            }
        }
    }

    let contbox_sel = Selector::parse("div.contbox").expect("static selector");
    let li_sel = Selector::parse("li").expect("static selector");
    let link_sel = Selector::parse("a[href]").expect("static selector");
    let span_sel = Selector::parse("span").expect("static selector");

    let mut items = Vec::new();
    let mut found_contbox = false;

    for container in document.select(&contbox_sel) {
        found_contbox = true;
        let category = container
            .value()
            .attr("id")
            .and_then(|id| {
                let suffix = id
                    .trim_start_matches("subTabContext")
                    .trim_start_matches("tabContext")
                    .trim();
                tab_categories.get(suffix).cloned()
            })
            .or_else(|| first_category.clone());

        for li in container.select(&li_sel) {
            if let Some(item) = extract_tab_item_from_li(&li, &link_sel, &span_sel, origin, &category) {
                items.push(item);
            }
        }
    }

    if !found_contbox {
        for li in document.select(&li_sel) {
            if let Some(item) =
                extract_tab_item_from_li(&li, &link_sel, &span_sel, origin, &first_category)
            {
                items.push(item);
            }
        }
    }

    Ok(items)
}

fn extract_tab_item_from_li(
    li: &scraper::ElementRef<'_>,
    link_sel: &Selector,
    span_sel: &Selector,
    origin: &str,
    category: &Option<String>,
) -> Option<CareerJobTabItem> {
    let link = li.select(link_sel).next()?;
    let href = link.value().attr("href")?;
    if !href.contains("showZwxx") {
        return None;
    }
    let zpxxid = extract_query_param(href, "zpxxid")?;
    let title = normalize_whitespace(&link.text().collect::<Vec<_>>().join(" "));
    if title.is_empty() {
        return None;
    }
    let date = li
        .select(span_sel)
        .next()
        .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
        .unwrap_or_default();

    Some(CareerJobTabItem {
        zpxxid,
        title,
        date,
        category: category.clone(),
        detail_url: resolve_url(origin, href),
    })
}

/// Parses the HTML job detail page returned by `/xsglxt/f/jyxt/anony/showZwxx?zpxxid={zpxxid}`.
pub fn parse_job_post_detail_html(
    zpxxid: &str,
    html: &str,
    base_url: &str,
) -> Result<CareerJobDetail, CareerAdapterError> {
    let document = Html::parse_document(html);
    let origin = base_url.trim_end_matches('/');

    let title_sel = Selector::parse(".banner-main h1, h1").expect("static selector");
    let title = document
        .select(&title_sel)
        .next()
        .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
        .unwrap_or_default();

    let meta_sel = Selector::parse(".banner-main .h1ass, .h1ass").expect("static selector");
    let publish_time = document
        .select(&meta_sel)
        .next()
        .and_then(|el| extract_publish_time(&el.text().collect::<Vec<_>>().join(" ")));

    let mut company = None;
    let mut company_nature = None;
    let mut company_scale = None;
    let mut industry = None;
    let mut job_type = None;
    let mut job_category = None;
    let mut degree = None;
    let mut headcount = None;
    let mut location = None;

    let tr_sel = Selector::parse("table#comTab tr").expect("static selector");
    let cell_sel = Selector::parse("th, td").expect("static selector");
    for tr in document.select(&tr_sel) {
        let cells: Vec<_> = tr.select(&cell_sel).collect();
        let mut idx = 0;
        while idx + 1 < cells.len() {
            if cells[idx].value().name().eq_ignore_ascii_case("th")
                && cells[idx + 1].value().name().eq_ignore_ascii_case("td")
            {
                let key = normalize_whitespace(&cells[idx].text().collect::<Vec<_>>().join(" "))
                    .trim_end_matches(&['：', ':'][..])
                    .to_owned();
                let val = clean_opt(Some(
                    cells[idx + 1].text().collect::<Vec<_>>().join(" "),
                ));
                match key.as_str() {
                    "公司名称" | "单位名称" => company = val,
                    "公司性质" | "单位性质" => company_nature = val,
                    "公司规模" => company_scale = val,
                    "公司行业" | "所属行业" => industry = val,
                    "职位性质" => job_type = val,
                    "职位类别" => job_category = val,
                    "学历要求" => degree = val,
                    "招聘人数" => headcount = val,
                    "工作地点" => location = val,
                    _ => {}
                }
                idx += 2;
            } else {
                idx += 1;
            }
        }
    }

    let content_html = extract_job_description_html(html);
    let content_text = extract_plain_text_from_html(&content_html);

    if title.is_empty() && content_text.is_empty() {
        return Err(CareerAdapterError::Parse(
            "job detail page did not contain a title or description body".to_owned(),
        ));
    }

    Ok(CareerJobDetail {
        zpxxid: zpxxid.trim().to_owned(),
        title,
        company,
        publish_time,
        company_nature,
        company_scale,
        industry,
        job_type,
        job_category,
        degree,
        headcount,
        location,
        content_text,
        content_html,
        detail_url: format!("{origin}{CAREER_JOB_DETAIL_PATH}?zpxxid={}", zpxxid.trim()),
    })
}

fn extract_publish_time(raw: &str) -> Option<String> {
    for label in ["更新时间：", "更新时间:", "发布时间：", "发布时间:"] {
        if let Some((_, rest)) = raw.split_once(label) {
            let segment = rest
                .split('|')
                .next()
                .unwrap_or(rest)
                .replace('\u{3000}', " ");
            let cleaned = normalize_whitespace(&segment);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

fn extract_job_description_html(html: &str) -> String {
    // `showZwxx` embeds the job description right after `<h2 class="company-headline">职位描述</h2>`
    // (often wrapped in an inner `<html><head>...</head><body>...</body></html>`).
    let slice = if let Some(marker) = html.find("company-headline") {
        let after_marker = &html[marker..];
        let after_h2 = after_marker
            .find("</h2>")
            .map(|pos| &after_marker[pos + 5..])
            .unwrap_or(after_marker);
        // Trim at the start of the right sidebar or footer if present.
        let end = after_h2
            .find("class=\"sideright")
            .or_else(|| after_h2.find("class='sideright"))
            .or_else(|| after_h2.find("class=\"footer"))
            .unwrap_or(after_h2.len());
        &after_h2[..end]
    } else {
        return String::new();
    };

    // If an inner `<body>...</body>` document is embedded, unwrap it cleanly.
    let lower = slice.to_ascii_lowercase();
    let inner = if let Some(body_start) = lower.find("<body") {
        if let Some(gt_rel) = slice[body_start..].find('>') {
            let content_start = body_start + gt_rel + 1;
            let content_end = lower[content_start..]
                .find("</body>")
                .map(|rel| content_start + rel)
                .unwrap_or(slice.len());
            &slice[content_start..content_end]
        } else {
            slice
        }
    } else {
        slice
    };

    inner
        .trim()
        .trim_start_matches("<br/>")
        .trim_start_matches("<br>")
        .trim()
        .to_owned()
}

fn extract_plain_text_from_html(fragment_html: &str) -> String {
    if fragment_html.trim().is_empty() {
        return String::new();
    }
    let fragment = Html::parse_fragment(fragment_html);
    let block_sel = Selector::parse("p, li, div, h1, h2, h3, h4, tr").expect("static selector");
    let mut lines = Vec::new();
    for el in fragment.select(&block_sel) {
        // Avoid duplicating outer wrapper divs when they contain nested block elements.
        if el.value().name().eq_ignore_ascii_case("div")
            && el.select(&block_sel).next().is_some()
        {
            continue;
        }
        let text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
        if !text.is_empty() && lines.last().map(String::as_str) != Some(text.as_str()) {
            lines.push(text);
        }
    }
    if lines.is_empty() {
        normalize_whitespace(&fragment.root_element().text().collect::<Vec<_>>().join(" "))
    } else {
        lines.join("\n")
    }
}

fn normalize_yyyymmdd(date: &str) -> Result<String, CareerAdapterError> {
    let trimmed = date.trim();
    let digits: String = if trimmed.len() == 10
        && trimmed.as_bytes()[4] == b'-'
        && trimmed.as_bytes()[7] == b'-'
    {
        trimmed.replace('-', "")
    } else {
        trimmed.to_owned()
    };
    if digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit()) {
        Ok(digits)
    } else {
        Err(CareerAdapterError::InvalidInput(
            "date must match YYYY-MM-DD or YYYYMMDD",
        ))
    }
}

fn format_yyyymmdd_as_iso(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &trimmed[0..4], &trimmed[4..6], &trimmed[6..8])
    } else {
        trimmed.to_owned()
    }
}

fn split_title_and_employer(raw: &str) -> (String, Option<String>) {
    if let Some((title, employer)) = raw.rsplit_once("————") {
        let title = title.trim().to_owned();
        let employer = employer.trim();
        if !title.is_empty() && !employer.is_empty() {
            return (title, Some(employer.to_owned()));
        }
    }
    (raw.to_owned(), None)
}

fn extract_query_param(url: &str, key: &str) -> Option<String> {
    let query = url.split('?').nth(1)?;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key && !v.is_empty() {
            return Some(v.to_owned());
        }
    }
    None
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

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| normalize_whitespace(&s))
        .filter(|s| !s.is_empty())
}

fn normalize_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CALENDAR_JSONP: &str = r#"thukit_career_cb([
        {"qsrq":"2026-12-22","zphmc":"以香为引，共调未来——《代号：香》2027届清华大学校园招聘宣讲暨面试专场"},
        {"qsrq":"2026-12-23","zphmc":"「心向往之·在学而思」学而思星途计划专项宣讲会 "}
    ])"#;

    const SAMPLE_DAILY_JSONP: &str = r#"thukit_career_cb([
        {
            "sjd":"晚上",
            "rq":"20261223",
            "zphid":"269043976",
            "sfzb":"否",
            "jssj":"21:00",
            "kssj":"19:00",
            "cddm":"9028720",
            "cdmcqc":"职业发展中心海博思创厅",
            "fblx":"专场",
            "bt":"「心向往之·在学而思」学而思星途计划专项宣讲会"
        }
    ])"#;

    const SAMPLE_JOBS_HTML: &str = r#"
    <ul>
        <li class="clearfix">
            <span>2026-11-06</span>
            <a ahref="/xsglxt/f/jyxt/anony/showZwxx?zpxxid=584630134&type=" href="javascript:void(0)" fbfw="外">中国移动九天人工智能科技公司2026年四季度实习生计划 正式启动————中移动信息技术有限公司</a>
        </li>
        <li class="clearfix">
            <span>2026-12-11</span>
            <a ahref="/xsglxt/f/jyxt/anony/showZwxx?zpxxid=590119645&type=" href="javascript:void(0)" fbfw="内">2027年度陕西省面向清华大学招录选调生公告————中共陕西省委组织部</a>
        </li>
    </ul>
    "#;

    #[test]
    fn parses_talk_calendar_jsonp() {
        let talks = parse_talk_calendar_jsonp(SAMPLE_CALENDAR_JSONP, JSONP_CALLBACK).unwrap();
        assert_eq!(talks.len(), 2);
        assert_eq!(talks[0].date, "2026-12-22");
        assert_eq!(talks[1].date, "2026-12-23");
        assert_eq!(
            talks[1].title,
            "「心向往之·在学而思」学而思星途计划专项宣讲会"
        );
    }

    #[test]
    fn parses_daily_talks_jsonp() {
        let talks =
            parse_daily_talks_jsonp(SAMPLE_DAILY_JSONP, JSONP_CALLBACK, DEFAULT_CAREER_BASE_URL)
                .unwrap();
        assert_eq!(talks.len(), 1);
        let talk = &talks[0];
        assert_eq!(talk.id.as_deref(), Some("269043976"));
        assert_eq!(talk.date, "2026-12-23");
        assert_eq!(talk.start_time.as_deref(), Some("19:00"));
        assert_eq!(talk.end_time.as_deref(), Some("21:00"));
        assert_eq!(talk.time_slot.as_deref(), Some("晚上"));
        assert_eq!(talk.venue.as_deref(), Some("职业发展中心海博思创厅"));
        assert_eq!(talk.category.as_deref(), Some("专场"));
        assert!(!talk.is_live);
        assert_eq!(
            talk.detail_url.as_deref(),
            Some("https://career.cic.tsinghua.edu.cn/xsglxt/f/jyxt/anony/gotoZpxxList?id=269043976")
        );
    }

    #[test]
    fn parses_empty_daily_talks_jsonp() {
        let talks =
            parse_daily_talks_jsonp("thukit_career_cb([])", JSONP_CALLBACK, DEFAULT_CAREER_BASE_URL)
                .unwrap();
        assert!(talks.is_empty());
    }

    #[test]
    fn parses_jobs_html_and_splits_employer() {
        let jobs = parse_jobs_html(SAMPLE_JOBS_HTML, DEFAULT_CAREER_BASE_URL).unwrap();
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].id, "584630134");
        assert_eq!(jobs[0].publish_date, "2026-11-06");
        assert_eq!(
            jobs[0].title,
            "中国移动九天人工智能科技公司2026年四季度实习生计划 正式启动"
        );
        assert_eq!(jobs[0].employer.as_deref(), Some("中移动信息技术有限公司"));
        assert_eq!(jobs[0].scope.as_deref(), Some("外"));
        assert_eq!(
            jobs[0].detail_url,
            "https://career.cic.tsinghua.edu.cn/xsglxt/f/jyxt/anony/showZwxx?zpxxid=584630134&type="
        );
        assert_eq!(jobs[1].scope.as_deref(), Some("内"));
    }

    #[test]
    fn normalizes_date_inputs() {
        assert_eq!(normalize_yyyymmdd("2026-12-23").unwrap(), "20261223");
        assert_eq!(normalize_yyyymmdd("20261223").unwrap(), "20261223");
        assert!(normalize_yyyymmdd("2026-12").is_err());
    }

    const SAMPLE_JOB_TABS_HTML: &str = r##"
    <div class="cont_list">
        <ul id="nabTag2" class="nabTag2">
            <li><a href="#" class="tag02"><span id="subNadTag1">招聘信息</span></a></li>
            <li><a href="#" class="tag01"><span id="subNadTag2">实习信息</span></a></li>
        </ul>
        <div id="subTabContext1" class="contbox">
            <ul>
                <li>
                    <A href="/xsglxt/f/jyxt/anony/showZwxx?zpxxid=565669009" target="_blank">2027届全国各地选调生信息汇总</A>
                    <span>2027-07-01</span>
                </li>
                <li>
                    <A href="/xsglxt/f/jyxt/anony/showZwxx?zpxxid=589495686" target="_blank">中国期货业协会2026年秋季校园招聘公告</A>
                    <span>2026-12-14</span>
                </li>
            </ul>
        </div>
        <div id="subTabContext2" class="contbox">
            <ul>
                <li>
                    <A href="/xsglxt/f/jyxt/anony/showZwxx?zpxxid=584630134" target="_blank">中国移动九天人工智能科技公司实习生计划</A>
                    <span>2026-11-06</span>
                </li>
            </ul>
        </div>
    </div>
    "##;

    const SAMPLE_JOB_DETAIL_HTML: &str = r#"
    <html>
    <body>
      <div class="banner">
        <div class="banner-main">
          <h1>中国移动九天人工智能科技公司2026年四季度实习生计划 正式启动</h1>
          <div class="clearfix">
            <div class="h1ass">更新时间： 2026.11.06　|　浏览次数：1310</div>
          </div>
        </div>
      </div>
      <div class="content teacher">
        <div class="sideleft left">
          <table id="comTab">
            <tr>
              <th>公司名称：</th><td>中移动信息技术有限公司</td>
              <th>公司性质：</th><td>国有企业</td>
            </tr>
            <tr>
              <th>公司规模：</th><td>1000人以上</td>
              <th>公司行业：</th><td>信息传输、软件和信息技术服务业</td>
            </tr>
            <tr>
              <th>职位性质：</th><td>实习</td>
              <th>职位类别：</th><td>其他人员</td>
            </tr>
            <tr>
              <th>学历要求：</th><td>本科,博士,硕士</td>
              <th>招聘人数：</th><td>200</td>
            </tr>
            <tr>
              <th>工作地点：</th><td colspan="3">北京市西城区</td>
            </tr>
          </table>
          <h2 class="company-headline">职位描述</h2>
          <br/>
          <!-- 职位描述 -->
          <html><head><title></title></head><body>
          <p><strong>一、公司简介</strong></p>
          <p>中移九天人工智能科技（北京）有限公司是中国移动组建的新兴专业化机构。</p>
          <p>热招岗位：AI开发岗、算法开发岗、软件开发岗。</p>
          </body></html>
        </div>
        <div class="sideright right">侧栏内容不应混入正文</div>
      </div>
    </body>
    </html>
    "#;

    #[test]
    fn parses_job_post_tabs_html() {
        let items = parse_job_post_tabs_html(SAMPLE_JOB_TABS_HTML, DEFAULT_CAREER_BASE_URL)
            .expect("should parse job tabs HTML");
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].zpxxid, "565669009");
        assert_eq!(items[0].title, "2027届全国各地选调生信息汇总");
        assert_eq!(items[0].date, "2027-07-01");
        assert_eq!(items[0].category.as_deref(), Some("招聘信息"));
        assert_eq!(
            items[0].detail_url,
            "https://career.cic.tsinghua.edu.cn/xsglxt/f/jyxt/anony/showZwxx?zpxxid=565669009"
        );
        assert_eq!(items[2].zpxxid, "584630134");
        assert_eq!(items[2].category.as_deref(), Some("实习信息"));
    }

    #[test]
    fn parses_job_post_detail_html() {
        let detail = parse_job_post_detail_html(
            "584630134",
            SAMPLE_JOB_DETAIL_HTML,
            DEFAULT_CAREER_BASE_URL,
        )
        .expect("should parse job detail HTML");
        assert_eq!(detail.zpxxid, "584630134");
        assert_eq!(
            detail.title,
            "中国移动九天人工智能科技公司2026年四季度实习生计划 正式启动"
        );
        assert_eq!(detail.company.as_deref(), Some("中移动信息技术有限公司"));
        assert_eq!(detail.publish_time.as_deref(), Some("2026.11.06"));
        assert_eq!(detail.company_nature.as_deref(), Some("国有企业"));
        assert_eq!(detail.company_scale.as_deref(), Some("1000人以上"));
        assert_eq!(detail.job_type.as_deref(), Some("实习"));
        assert_eq!(detail.degree.as_deref(), Some("本科,博士,硕士"));
        assert_eq!(detail.headcount.as_deref(), Some("200"));
        assert_eq!(detail.location.as_deref(), Some("北京市西城区"));
        assert!(detail.content_html.contains("中移九天人工智能科技"));
        assert!(detail.content_text.contains("一、公司简介"));
        assert!(detail.content_text.contains("AI开发岗"));
        assert!(!detail.content_text.contains("侧栏内容不应混入正文"));
        assert_eq!(
            detail.detail_url,
            "https://career.cic.tsinghua.edu.cn/xsglxt/f/jyxt/anony/showZwxx?zpxxid=584630134"
        );
    }

    #[test]
    fn rejects_empty_job_post_detail_html() {
        let err = parse_job_post_detail_html("123", "<html><body></body></html>", DEFAULT_CAREER_BASE_URL)
            .expect_err("empty detail page should error");
        assert!(matches!(err, CareerAdapterError::Parse(_)));
    }
}
