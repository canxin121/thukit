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
}
