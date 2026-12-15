//! Fixed, read-only access to the university calendar published by the
//! campus-app service. Image bytes never cause Flutter to issue HTTP itself.

use reqwest::{StatusCode, Url, header::CONTENT_TYPE};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    captcha_image::jpeg_dimensions,
    telemetry::timing::{BoundedBodyError, read_bounded_bytes},
    transport::CampusHttpTransport,
};

pub const SCHOOL_CALENDAR_ORIGIN: &str = "https://app.cs.tsinghua.edu.cn/";
pub const SCHOOL_CALENDAR_YEAR_PATH: &str = "/Api/SchoolCalendarYear";
const MAX_YEAR_BODY: usize = 4096;
const MAX_IMAGE_BODY: usize = 12 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchoolCalendarImage {
    pub latest_year: u32,
    pub year: u32,
    pub semester: String,
    pub language: String,
    pub image_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchoolCalendarError {
    Config,
    Selection,
    Route,
    Http,
    Unavailable,
    Network,
    Limit,
    Format,
}

impl SchoolCalendarError {
    pub const fn diagnostic_code(self) -> &'static str {
        match self {
            Self::Config => "school_calendar_config",
            Self::Selection => "school_calendar_selection",
            Self::Route => "school_calendar_route",
            Self::Http => "school_calendar_http",
            Self::Unavailable => "school_calendar_unavailable",
            Self::Network => "school_calendar_network",
            Self::Limit => "school_calendar_limit",
            Self::Format => "school_calendar_format",
        }
    }
}

pub struct SchoolCalendarReader {
    origin: Url,
    transport: CampusHttpTransport,
}

impl SchoolCalendarReader {
    pub fn for_app_service(transport: CampusHttpTransport) -> Result<Self, SchoolCalendarError> {
        let origin = Url::parse(SCHOOL_CALENDAR_ORIGIN).map_err(|_| SchoolCalendarError::Config)?;
        Ok(Self { origin, transport })
    }

    /// A requested year is constrained by the server's latest published year.
    /// `None` opens the latest year without trusting the client's clock.
    pub async fn read(
        &self,
        requested_year: Option<u32>,
        semester: &str,
        language: &str,
    ) -> Result<SchoolCalendarImage, SchoolCalendarError> {
        let semester_number = match semester {
            "autumn" => 1,
            "spring" => 2,
            _ => return Err(SchoolCalendarError::Selection),
        };
        if !matches!(language, "zh" | "en") {
            return Err(SchoolCalendarError::Selection);
        }
        if requested_year.is_some_and(|year| !(2000..=2100).contains(&year)) {
            return Err(SchoolCalendarError::Selection);
        }

        let year_bytes = self
            .fetch(SCHOOL_CALENDAR_YEAR_PATH, MAX_YEAR_BODY, false)
            .await?;
        let latest_year = parse_latest_year(&year_bytes)?;
        let year = requested_year.unwrap_or(latest_year);
        if year > latest_year {
            return Err(SchoolCalendarError::Selection);
        }
        let path = format!("/xiaoli/{language}/{year}-{semester_number}.jpg");
        let image_bytes = self.fetch(&path, MAX_IMAGE_BODY, true).await?;
        let (width, height) = jpeg_dimensions(&image_bytes).ok_or(SchoolCalendarError::Format)?;
        if !image_bytes.ends_with(&[0xff, 0xd9])
            || width == 0
            || height == 0
            || width > 12000
            || height > 12000
            || u64::from(width) * u64::from(height) > 80_000_000
        {
            return Err(SchoolCalendarError::Format);
        }
        Ok(SchoolCalendarImage {
            latest_year,
            year,
            semester: semester.to_owned(),
            language: language.to_owned(),
            image_bytes,
        })
    }

    async fn fetch(
        &self,
        path: &str,
        limit: usize,
        image: bool,
    ) -> Result<Vec<u8>, SchoolCalendarError> {
        let target = self
            .origin
            .join(path)
            .map_err(|_| SchoolCalendarError::Config)?;
        if target.scheme() != self.origin.scheme()
            || target.host_str() != self.origin.host_str()
            || target.port_or_known_default() != self.origin.port_or_known_default()
            || target.path() != path
            || target.query().is_some()
            || target.fragment().is_some()
        {
            return Err(SchoolCalendarError::Route);
        }
        // The shared transport gate still owns the HTTP request, but this
        // fixed public route must expose a 302 for rejection rather than
        // following a same-origin login or moved-image path.
        let request = self
            .transport
            .client()
            .get(target.clone())
            .build()
            .map_err(|_| SchoolCalendarError::Config)?;
        let response = self
            .transport
            .execute_once(self.transport.client(), request)
            .await
            .map_err(|_| SchoolCalendarError::Network)?;
        if response.url() != &target
            || response.status().is_redirection()
            || response.headers().contains_key(reqwest::header::LOCATION)
        {
            return Err(SchoolCalendarError::Route);
        }
        if response.status() == StatusCode::NOT_FOUND {
            return Err(SchoolCalendarError::Unavailable);
        }
        if response.status() != StatusCode::OK {
            return Err(SchoolCalendarError::Http);
        }
        let mime = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let allowed = if image {
            mime == "image/jpeg"
        } else {
            matches!(mime.as_str(), "application/json" | "text/plain")
        };
        if !allowed
            || response
                .content_length()
                .is_some_and(|length| length > limit as u64)
        {
            return Err(if allowed {
                SchoolCalendarError::Limit
            } else {
                SchoolCalendarError::Format
            });
        }
        read_bounded_bytes(response, limit)
            .await
            .map_err(|error| match error {
                BoundedBodyError::Request(_) => SchoolCalendarError::Network,
                BoundedBodyError::TooLarge => SchoolCalendarError::Limit,
            })
    }
}

fn parse_latest_year(body: &[u8]) -> Result<u32, SchoolCalendarError> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| SchoolCalendarError::Format)?;
    let year = value
        .as_object()
        .and_then(|object| object.get("year"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|year| u32::try_from(year).ok())
        .ok_or(SchoolCalendarError::Format)?;
    if !(2000..=2100).contains(&year) {
        return Err(SchoolCalendarError::Format);
    }
    Ok(year)
}

// ----------------------------------------------------------------------------
// Official INFO School Calendar Authority Source (`P_XSSY_YSJ_XL` / `LM_XL`)
// ----------------------------------------------------------------------------

/// INFO portal student home card identifier for the official school calendar.
pub const INFO_SCHOOL_CALENDAR_CARD_ID: &str = "P_XSSY_YSJ_XL";

/// INFO news column identifier (`lmid`) for the official school calendar.
pub const INFO_SCHOOL_CALENDAR_COLUMN_ID: &str = "LM_XL";

/// INFO news detail endpoint serving `LM_XL` school calendar announcements.
pub const INFO_SCHOOL_CALENDAR_DETAIL_PATH: &str = "/b/info/xxfb_fg/xnzx/template/detail";

/// INFO CKEditor file download path hosting high-resolution school calendar images
/// (`/b/ckeditor/downloadFiles?wjid=...&dxid=LM_XL`).
pub const INFO_SCHOOL_CALENDAR_CKEDITOR_DOWNLOAD_PATH: &str = "/b/ckeditor/downloadFiles";

/// Holiday schedule / class-adjustment notice linked inside the official INFO school calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficialSchoolCalendarNotice {
    pub title: String,
    pub url: String,
    pub diagram_url: Option<String>,
}

/// Authoritative school calendar metadata & media links parsed from INFO
/// `P_XSSY_YSJ_XL` / `LM_XL` detail JSON or HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficialSchoolCalendarInfo {
    pub xxid: Option<String>,
    pub column_id: String,
    pub title: String,
    pub published_at: Option<String>,
    pub department: Option<String>,
    /// High-resolution calendar image URLs (e.g. `/b/ckeditor/downloadFiles?wjid=...&dxid=LM_XL`).
    pub calendar_image_urls: Vec<String>,
    /// Route or URL pointing to the English version of the school calendar, when present.
    pub english_calendar_url: Option<String>,
    /// Holiday break and class-rescheduling notices referenced on the calendar page.
    pub holiday_notices: Vec<OfficialSchoolCalendarNotice>,
    /// Dedicated class-adjustment diagram URLs (调课示意图).
    pub adjustment_diagram_urls: Vec<String>,
    /// Raw HTML body retained for fallback rendering.
    pub raw_html: String,
}

/// Returns true if `url` points to a CKEditor school calendar file download
/// (`/b/ckeditor/downloadFiles` carrying `wjid=` and/or `dxid=LM_XL`).
pub fn is_ckeditor_calendar_file_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("/b/ckeditor/downloadfiles")
        && (lower.contains("wjid=") || lower.contains("dxid=lm_xl"))
}

/// Builds a CKEditor file download URL (`/b/ckeditor/downloadFiles?wjid=...&dxid=...`).
pub fn build_ckeditor_download_url(
    base_url: &str,
    wjid: &str,
    dxid: &str,
) -> Result<String, SchoolCalendarError> {
    let wjid = wjid.trim();
    let dxid = dxid.trim();
    if wjid.is_empty() || dxid.is_empty() {
        return Err(SchoolCalendarError::Selection);
    }
    let origin = Url::parse(base_url).map_err(|_| SchoolCalendarError::Config)?;
    let mut target = origin
        .join(INFO_SCHOOL_CALENDAR_CKEDITOR_DOWNLOAD_PATH)
        .map_err(|_| SchoolCalendarError::Config)?;
    target
        .query_pairs_mut()
        .append_pair("wjid", wjid)
        .append_pair("dxid", dxid);
    Ok(target.into())
}

/// Parses an INFO `P_XSSY_YSJ_XL` / `LM_XL` detail JSON response into
/// [`OfficialSchoolCalendarInfo`].
///
/// Accepts standard INFO news envelopes (`{"result":"success","object":{...}}`),
/// direct detail objects, or list envelopes (`dataList`/`resultsList`) by selecting
/// the first calendar entry.
pub fn parse_official_school_calendar_json(
    body: &str,
    base_url: Option<&str>,
) -> Result<OfficialSchoolCalendarInfo, SchoolCalendarError> {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(SchoolCalendarError::Format);
    }
    let root: Value = serde_json::from_str(trimmed).map_err(|_| SchoolCalendarError::Format)?;

    if let Some(obj) = root.as_object()
        && let Some(result) = obj.get("result").and_then(Value::as_str)
        && !matches!(
            result.trim().to_ascii_lowercase().as_str(),
            "success" | "ok" | "true" | "0" | "200"
        )
    {
        return Err(SchoolCalendarError::Unavailable);
    }

    let detail_obj = extract_calendar_detail_object(&root).ok_or(SchoolCalendarError::Format)?;
    let xxid = pick_json_string(detail_obj, &["xxid", "id", "xxId"]);
    let column_id = pick_json_string(detail_obj, &["lmid", "lmId", "dxid"])
        .unwrap_or_else(|| INFO_SCHOOL_CALENDAR_COLUMN_ID.to_owned());
    let title = pick_json_string(detail_obj, &["bt", "bt_show", "title", "mc"])
        .unwrap_or_else(|| "清华大学校历".to_owned());
    let published_at = pick_json_string(
        detail_obj,
        &["fbsj", "fbsjStr", "publishTime", "cjsj", "xgsj"],
    );
    let department = pick_json_string(detail_obj, &["fbdw", "lydw", "fbdwmc", "department"]);
    let html_body = pick_json_string(detail_obj, &["nr", "content", "xxnr", "html"])
        .unwrap_or_default();

    let mut info = if html_body.trim().is_empty() {
        OfficialSchoolCalendarInfo {
            xxid: None,
            column_id: column_id.clone(),
            title: title.clone(),
            published_at: None,
            department: None,
            calendar_image_urls: Vec::new(),
            english_calendar_url: None,
            holiday_notices: Vec::new(),
            adjustment_diagram_urls: Vec::new(),
            raw_html: String::new(),
        }
    } else {
        parse_official_school_calendar_html(&html_body, base_url)?
    };

    // Also inspect attachment arrays (`fjList` / `attachments` / `files`) if present.
    for key in ["fjList", "attachments", "files"] {
        if let Some(arr) = detail_obj.get(key).and_then(Value::as_array) {
            for item in arr {
                let Some(att) = item.as_object() else {
                    continue;
                };
                let att_name = pick_json_string(att, &["wjmc", "name", "filename", "title"])
                    .unwrap_or_default();
                let att_url = pick_json_string(att, &["url", "href", "lj", "downloadUrl"])
                    .map(|u| resolve_optional_url(base_url, &u))
                    .or_else(|| {
                        let wjid = pick_json_string(att, &["wjid", "fileId", "id"])?;
                        let dxid = pick_json_string(att, &["dxid", "lmid"])
                            .unwrap_or_else(|| column_id.clone());
                        if let Some(base) = base_url {
                            build_ckeditor_download_url(base, &wjid, &dxid).ok()
                        } else {
                            Some(format!(
                                "{INFO_SCHOOL_CALENDAR_CKEDITOR_DOWNLOAD_PATH}?wjid={wjid}&dxid={dxid}"
                            ))
                        }
                    });
                let Some(resolved_url) = att_url else {
                    continue;
                };
                if is_adjustment_diagram_label(&att_name) {
                    push_unique(&mut info.adjustment_diagram_urls, resolved_url);
                } else if is_english_label(&att_name) && info.english_calendar_url.is_none() {
                    info.english_calendar_url = Some(resolved_url);
                } else if is_image_or_calendar_download(&resolved_url, &att_name) {
                    push_unique(&mut info.calendar_image_urls, resolved_url);
                }
            }
        }
    }

    info.xxid = xxid;
    info.column_id = column_id;
    info.title = title;
    info.published_at = published_at;
    info.department = department;

    if info.calendar_image_urls.is_empty()
        && info.english_calendar_url.is_none()
        && info.holiday_notices.is_empty()
        && info.adjustment_diagram_urls.is_empty()
        && info.raw_html.trim().is_empty()
    {
        return Err(SchoolCalendarError::Format);
    }

    Ok(info)
}

/// Parses an HTML fragment or document from INFO `P_XSSY_YSJ_XL` / `LM_XL` into
/// [`OfficialSchoolCalendarInfo`].
pub fn parse_official_school_calendar_html(
    html: &str,
    base_url: Option<&str>,
) -> Result<OfficialSchoolCalendarInfo, SchoolCalendarError> {
    let trimmed = html.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(SchoolCalendarError::Format);
    }

    let doc = Html::parse_document(trimmed);
    let title = Selector::parse("h1, h2, h3, title")
        .ok()
        .and_then(|sel| {
            doc.select(&sel)
                .map(clean_element_text)
                .find(|t| !t.is_empty())
        })
        .unwrap_or_else(|| "清华大学校历".to_owned());

    let mut calendar_image_urls = Vec::new();
    let mut english_calendar_url = None;
    let mut holiday_notices: Vec<OfficialSchoolCalendarNotice> = Vec::new();
    let mut adjustment_diagram_urls = Vec::new();

    if let Ok(img_sel) = Selector::parse("img[src]") {
        for img in doc.select(&img_sel) {
            let Some(src) = img.value().attr("src").map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let resolved = resolve_optional_url(base_url, src);
            let alt = img
                .value()
                .attr("alt")
                .or_else(|| img.value().attr("title"))
                .unwrap_or_default();
            if is_adjustment_diagram_label(alt) {
                push_unique(&mut adjustment_diagram_urls, resolved);
            } else {
                push_unique(&mut calendar_image_urls, resolved);
            }
        }
    }

    if let Ok(a_sel) = Selector::parse("a[href]") {
        for anchor in doc.select(&a_sel) {
            let Some(href) = anchor
                .value()
                .attr("href")
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "#" && !s.to_ascii_lowercase().starts_with("javascript:"))
            else {
                continue;
            };
            let resolved = resolve_optional_url(base_url, href);
            let label = clean_element_text(anchor);
            let title_attr = anchor.value().attr("title").unwrap_or_default();
            let combined = if label.is_empty() {
                title_attr.trim().to_owned()
            } else {
                label
            };

            if is_english_calendar_link(&combined, &resolved) && english_calendar_url.is_none() {
                english_calendar_url = Some(resolved);
                continue;
            }

            if is_adjustment_diagram_label(&combined) {
                if let Some(last) = holiday_notices.last_mut()
                    && last.diagram_url.is_none()
                {
                    last.diagram_url = Some(resolved.clone());
                }
                push_unique(&mut adjustment_diagram_urls, resolved);
                continue;
            }

            if is_holiday_notice_label(&combined) {
                let diagram_url = anchor
                    .value()
                    .attr("data-diagram")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|d| resolve_optional_url(base_url, d));
                if let Some(ref d) = diagram_url {
                    push_unique(&mut adjustment_diagram_urls, d.clone());
                }
                if !holiday_notices.iter().any(|n| n.url == resolved) {
                    holiday_notices.push(OfficialSchoolCalendarNotice {
                        title: combined,
                        url: resolved,
                        diagram_url,
                    });
                }
                continue;
            }

            if is_ckeditor_calendar_file_url(&resolved)
                || is_image_or_calendar_download(&resolved, &combined)
            {
                push_unique(&mut calendar_image_urls, resolved);
            }
        }
    }

    Ok(OfficialSchoolCalendarInfo {
        xxid: None,
        column_id: INFO_SCHOOL_CALENDAR_COLUMN_ID.to_owned(),
        title,
        published_at: None,
        department: None,
        calendar_image_urls,
        english_calendar_url,
        holiday_notices,
        adjustment_diagram_urls,
        raw_html: trimmed.to_owned(),
    })
}

fn extract_calendar_detail_object(root: &Value) -> Option<&Map<String, Value>> {
    if let Some(arr) = root.as_array() {
        return arr.first().and_then(Value::as_object);
    }
    let obj = root.as_object()?;
    if let Some(inner) = obj.get("object") {
        if let Some(m) = inner.as_object() {
            for list_key in ["dataList", "resultsList", "list", "rows"] {
                if let Some(first) = m
                    .get(list_key)
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_object)
                {
                    return Some(first);
                }
            }
            return Some(m);
        }
        if let Some(arr) = inner.as_array() {
            return arr.first().and_then(Value::as_object);
        }
    }
    for list_key in ["dataList", "resultsList", "data", "list", "rows"] {
        if let Some(val) = obj.get(list_key) {
            if let Some(m) = val.as_object() {
                return Some(m);
            }
            if let Some(first) = val
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_object)
            {
                return Some(first);
            }
        }
    }
    Some(obj)
}

fn pick_json_string(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            match val {
                Value::String(s) => {
                    let t = s.trim();
                    if !t.is_empty() && !t.eq_ignore_ascii_case("null") {
                        return Some(t.to_owned());
                    }
                }
                Value::Number(n) => return Some(n.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn resolve_optional_url(base_url: Option<&str>, href: &str) -> String {
    let trimmed = href.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_owned();
    }
    if let Some(base) = base_url
        && let Ok(origin) = Url::parse(base)
        && let Ok(joined) = origin.join(trimmed)
    {
        return joined.into();
    }
    trimmed.to_owned()
}

fn clean_element_text(el: ElementRef<'_>) -> String {
    el.text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn push_unique(vec: &mut Vec<String>, item: String) {
    if !item.is_empty() && !vec.contains(&item) {
        vec.push(item);
    }
}

fn is_english_label(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    text.contains("英文") || lower.contains("english")
}

fn is_english_calendar_link(label: &str, url: &str) -> bool {
    let lower_label = label.to_ascii_lowercase();
    let lower_url = url.to_ascii_lowercase();
    label.contains("英文版")
        || label.contains("英文校历")
        || lower_label.contains("english")
        || (lower_url.contains("calendar") && (lower_url.contains("/en") || lower_url.contains("lang=en")))
        || lower_url.contains("lm_xl_en")
        || lower_url.contains("xl_en")
}

fn is_adjustment_diagram_label(text: &str) -> bool {
    text.contains("调课示意图")
        || text.contains("示意图")
        || text.contains("调课图")
        || text.contains("调休图")
}

fn is_holiday_notice_label(text: &str) -> bool {
    text.contains("放假")
        || text.contains("调课")
        || text.contains("节假日")
        || text.contains("调休")
        || text.contains("假期")
}

fn is_image_or_calendar_download(url: &str, label: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    is_ckeditor_calendar_file_url(url)
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".webp")
        || label.contains("校历")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_latest_year_validates_bounds() {
        assert_eq!(parse_latest_year(br#"{"year":2026}"#), Ok(2026));
        assert_eq!(
            parse_latest_year(br#"{"year":1999}"#),
            Err(SchoolCalendarError::Format)
        );
        assert_eq!(
            parse_latest_year(b"not-json"),
            Err(SchoolCalendarError::Format)
        );
    }

    #[test]
    fn build_and_detect_ckeditor_calendar_file_url() {
        let url = build_ckeditor_download_url(
            "https://info2021.tsinghua.edu.cn",
            "FILE_2026_XL",
            INFO_SCHOOL_CALENDAR_COLUMN_ID,
        )
        .expect("build ckeditor url");
        assert_eq!(
            url,
            "https://info2021.tsinghua.edu.cn/b/ckeditor/downloadFiles?wjid=FILE_2026_XL&dxid=LM_XL"
        );
        assert!(is_ckeditor_calendar_file_url(&url));
        assert!(!is_ckeditor_calendar_file_url("https://example.com/foo.jpg"));
    }

    #[test]
    fn parse_official_school_calendar_json_extracts_images_english_and_holiday_notices() {
        let payload = r#"{
            "result": "success",
            "object": {
                "xxid": "XL202601",
                "lmid": "LM_XL",
                "bt": "2025-2026学年度清华大学校历",
                "fbsj": "2025-08-20 10:00:00",
                "fbdw": "教务处",
                "nr": "<div><p><img src=\"/b/ckeditor/downloadFiles?wjid=IMG001&amp;dxid=LM_XL\" alt=\"2025-2026学年校历\"/></p><p><a href=\"/f/info/xxfb_fg/xnzx/template/detail?xxid=EN2026&amp;lmid=LM_XL_EN\">English Version / 英文版校历</a></p><p><a href=\"/f/info/xxfb_fg/xnzx/template/detail?xxid=HOL001\">关于2026年劳动节放假调课安排的通知</a></p><p><a href=\"/b/ckeditor/downloadFiles?wjid=DIAG001&amp;dxid=LM_XL\">劳动节放假调课示意图</a></p></div>"
            }
        }"#;

        let info = parse_official_school_calendar_json(
            payload,
            Some("https://info2021.tsinghua.edu.cn"),
        )
        .expect("parse official calendar json");

        assert_eq!(info.xxid.as_deref(), Some("XL202601"));
        assert_eq!(info.column_id, "LM_XL");
        assert_eq!(info.title, "2025-2026学年度清华大学校历");
        assert_eq!(info.department.as_deref(), Some("教务处"));
        assert_eq!(
            info.calendar_image_urls,
            vec!["https://info2021.tsinghua.edu.cn/b/ckeditor/downloadFiles?wjid=IMG001&dxid=LM_XL"]
        );
        assert_eq!(
            info.english_calendar_url.as_deref(),
            Some("https://info2021.tsinghua.edu.cn/f/info/xxfb_fg/xnzx/template/detail?xxid=EN2026&lmid=LM_XL_EN")
        );
        assert_eq!(info.holiday_notices.len(), 1);
        assert_eq!(
            info.holiday_notices[0].title,
            "关于2026年劳动节放假调课安排的通知"
        );
        assert_eq!(
            info.holiday_notices[0].diagram_url.as_deref(),
            Some("https://info2021.tsinghua.edu.cn/b/ckeditor/downloadFiles?wjid=DIAG001&dxid=LM_XL")
        );
        assert_eq!(
            info.adjustment_diagram_urls,
            vec!["https://info2021.tsinghua.edu.cn/b/ckeditor/downloadFiles?wjid=DIAG001&dxid=LM_XL"]
        );
    }

    #[test]
    fn parse_official_school_calendar_json_rejects_error_and_empty() {
        assert_eq!(
            parse_official_school_calendar_json("", None),
            Err(SchoolCalendarError::Format)
        );
        assert_eq!(
            parse_official_school_calendar_json(r#"{"result":"error"}"#, None),
            Err(SchoolCalendarError::Unavailable)
        );
    }
}
