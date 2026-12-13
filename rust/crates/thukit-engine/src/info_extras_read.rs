//! Read-only INFO news enhancements and graduate / zhjw gap parsers.
//!
//! Covers endpoint path constants, typed DTOs, and strict parsers for:
//! - INFO campus news carousel (`XueXiaoXinWen/json`)
//! - INFO student news channels (`getLmlistByGkfw`)
//! - INFO home news sections (`getindex`)
//! - INFO news like-status checks (`isLike/XXFB`)
//! - zhjw graduate self-print applications (transcript & enrollment EasyUI JSON)
//! - zhjw graduate academic progress HTML tables (`pyhj.v_pyhj_bss_jbxx.do?m=ssxx`)
//!   with all mutating/action controls stripped so output is strictly read-only.

use std::collections::HashSet;

use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

/// INFO campus headline carousel JSON endpoint.
pub const NEWS_CAROUSEL_PATH: &str = "/b/XueXiaoXinWen/json";

/// INFO student news channel list endpoint (`oType=xs&lmid=all`).
pub const NEWS_STUDENT_CHANNELS_PATH: &str = "/b/info/xxfb_fg/xnzx/lm/getLmlistByGkfw";

/// INFO home news section list endpoint (`lmid=...&preview=N`).
pub const NEWS_HOME_SECTION_PATH: &str = "/b/info/xxfb_fg/xnzx/getindex";

/// INFO news attachment download endpoint (`?fileId={wjid}`).
pub const NEWS_ATTACHMENT_DOWNLOAD_PATH: &str = "/f/wj/openNewWindow";

/// INFO news like-status query path prefix (`/{xxid}`).
pub const NEWS_IS_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/isLike/XXFB";

/// INFO news add-like path prefix (`/{xxid}`).
pub const NEWS_ADD_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/addLike/XXFB";

/// INFO news remove-like path prefix (`/{xxid}`).
pub const NEWS_DEL_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/delLike/XXFB";

/// zhjw graduate exam schedule endpoint.
pub const ZHJW_GRAD_EXAMS_PATH: &str = "/jxmh.do?m=yjs_ksSearch";

/// zhjw graduate English transcript endpoint.
pub const ZHJW_ENGLISH_TRANSCRIPT_PATH: &str = "/cj.cjCjbAll.do?m=yjs_cjdcx&cjdlx=yw";

/// zhjw graduate academic progress HTML page endpoint.
pub const ZHJW_GRAD_PROGRESS_PATH: &str = "/pyhj.v_pyhj_bss_jbxx.do?m=ssxx";

/// zhjw graduate self-print transcript application list JSON endpoint.
pub const ZHJW_SELF_PRINT_TRANSCRIPT_JSON_PATH: &str =
    "/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do?cm=loadJsonData";

/// zhjw graduate self-print enrollment certificate application list JSON endpoint.
pub const ZHJW_SELF_PRINT_ENROLLMENT_JSON_PATH: &str =
    "/cjddyb.v_zzfw_zdzm_yjsdysq_yjs.do?cm=loadJsonData";

/// zhjw graduate self-print free electronic transcript PDF download prefix (`{sqid}`).
pub const ZHJW_SELF_PRINT_PDF_PREFIX: &str =
    "/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do?cm=download_yjsdzcjd_mf&sqid=";

/// Errors produced by INFO extras and graduate/zhjw read-only parsers.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum InfoExtrasError {
    #[error("response body is empty")]
    EmptyBody,

    #[error("failed to parse JSON payload: {0}")]
    InvalidJson(String),

    #[error("service returned non-success result `{result}`{}", message.as_deref().map(|m| format!(": {m}")).unwrap_or_default())]
    ApiFailure {
        result: String,
        message: Option<String>,
    },

    #[error("unexpected payload structure: {0}")]
    UnexpectedStructure(String),

    #[error("missing required field `{field}` in {context}")]
    MissingField {
        context: &'static str,
        field: &'static str,
    },

    #[error("invalid value for field `{field}` in {context}: {detail}")]
    InvalidFieldValue {
        context: &'static str,
        field: &'static str,
        detail: String,
    },

    #[error("unsupported self-print application kind `{0}` (expected `transcript` or `enrollment`)")]
    InvalidSelfPrintKind(String),

    #[error("graduate progress HTML did not contain recognizable tables: {0}")]
    InvalidHtml(String),
}

/// A headline carousel item from `NEWS_CAROUSEL_PATH` (`/b/XueXiaoXinWen/json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusHeadlineItem {
    pub title: String,
    pub url: String,
    pub image_url: String,
    pub summary: String,
}

/// A student-accessible INFO news channel from `NEWS_STUDENT_CHANNELS_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoStudentNewsChannel {
    pub id: String,
    pub name: String,
    pub name_en: String,
    pub channel_type: String,
}

/// A news item displayed in an INFO home section (`NEWS_HOME_SECTION_PATH`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoHomeNewsItem {
    pub id: String,
    pub title: String,
    pub published_at: String,
    pub department: String,
    pub url: String,
    pub is_pinned: bool,
}

/// A graduate self-print application row from zhjw EasyUI JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfPrintApplication {
    pub id: String,
    pub kind: String,
    pub title_or_type: String,
    pub status: String,
    pub created_at: String,
    pub copies: u32,
    pub download_path: Option<String>,
}

/// One read-only table section from the graduate academic progress page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduateProgressSection {
    pub title: String,
    pub rows: Vec<Vec<String>>,
}

/// Full read-only graduate academic progress overview parsed from `ZHJW_GRAD_PROGRESS_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduateProgressOverview {
    pub sections: Vec<GraduateProgressSection>,
}

/// Binary payload returned by an INFO portal attachment or document download
/// endpoint (e.g. `/f/wj/openNewWindow?fileId={wjid}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoDownloadedFile {
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

/// Builds the relative download path for an INFO news attachment (`?fileId={wjid}`).
pub fn news_attachment_download_path(file_id: &str) -> Result<String, InfoExtrasError> {
    let trimmed = validate_identifier(file_id, "attachment", "fileId")?;
    Ok(format!("{NEWS_ATTACHMENT_DOWNLOAD_PATH}?fileId={trimmed}"))
}

/// Builds the relative like-status path for an INFO news item (`/{xxid}`).
pub fn news_is_like_path(xxid: &str) -> Result<String, InfoExtrasError> {
    let trimmed = validate_identifier(xxid, "isLike", "xxid")?;
    Ok(format!("{NEWS_IS_LIKE_PREFIX}/{trimmed}"))
}

/// Builds the relative add-like path for an INFO news item (`/{xxid}`).
pub fn news_add_like_path(xxid: &str) -> Result<String, InfoExtrasError> {
    let trimmed = validate_identifier(xxid, "addLike", "xxid")?;
    Ok(format!("{NEWS_ADD_LIKE_PREFIX}/{trimmed}"))
}

/// Builds the relative delete-like path for an INFO news item (`/{xxid}`).
pub fn news_del_like_path(xxid: &str) -> Result<String, InfoExtrasError> {
    let trimmed = validate_identifier(xxid, "delLike", "xxid")?;
    Ok(format!("{NEWS_DEL_LIKE_PREFIX}/{trimmed}"))
}

/// Builds the relative free electronic transcript PDF download path for `sqid`.
pub fn self_print_pdf_download_path(sqid: &str) -> Result<String, InfoExtrasError> {
    let trimmed = validate_identifier(sqid, "self_print_pdf", "sqid")?;
    Ok(format!("{ZHJW_SELF_PRINT_PDF_PREFIX}{trimmed}"))
}

/// Parses campus headline items from `/b/XueXiaoXinWen/json`.
pub fn parse_campus_headlines(body: &str) -> Result<Vec<CampusHeadlineItem>, InfoExtrasError> {
    let root = parse_json_body(body)?;
    let items = extract_item_array(
        &root,
        "campus headlines",
        &["object", "data", "dataList", "list", "rows", "items"],
    )?;

    let mut out = Vec::with_capacity(items.len());
    for entry in items {
        let obj = entry.as_object().ok_or_else(|| {
            InfoExtrasError::UnexpectedStructure(
                "campus headline entry must be a JSON object".to_owned(),
            )
        })?;
        let title = required_str(
            obj,
            "campus headline",
            "title",
            &["title", "bt_show", "bt", "mc"],
        )?;
        let url = required_str(obj, "campus headline", "url", &["url", "link", "href", "lj"])?;
        let image_url = optional_str(
            obj,
            &[
                "image_url",
                "imageUrl",
                "imgUrl",
                "img",
                "picUrl",
                "pic",
                "tplj",
            ],
        );
        let summary = optional_str(
            obj,
            &["summary", "digest", "desc", "description", "zy", "jj", "content"],
        );
        out.push(CampusHeadlineItem {
            title,
            url,
            image_url,
            summary,
        });
    }
    Ok(out)
}

/// Parses student news channels from `/b/info/xxfb_fg/xnzx/lm/getLmlistByGkfw`.
pub fn parse_student_news_channels(
    body: &str,
) -> Result<Vec<InfoStudentNewsChannel>, InfoExtrasError> {
    let root = parse_json_body(body)?;
    let items = extract_item_array(
        &root,
        "student news channels",
        &["object", "data", "dataList", "list", "rows"],
    )?;

    let mut out = Vec::with_capacity(items.len());
    for entry in items {
        let obj = entry.as_object().ok_or_else(|| {
            InfoExtrasError::UnexpectedStructure(
                "student news channel entry must be a JSON object".to_owned(),
            )
        })?;
        let id = required_str(obj, "student news channel", "lmid", &["lmid", "id"])?;
        let name = required_str(obj, "student news channel", "mc", &["mc", "name"])?;
        let name_en = optional_str(obj, &["mc_en", "name_en", "nameEn"]);
        let channel_type = optional_str(obj, &["lmlxm", "channel_type", "channelType"]);
        out.push(InfoStudentNewsChannel {
            id,
            name,
            name_en,
            channel_type,
        });
    }
    Ok(out)
}

/// Parses home news section items from `/b/info/xxfb_fg/xnzx/getindex`.
pub fn parse_home_news_section(body: &str) -> Result<Vec<InfoHomeNewsItem>, InfoExtrasError> {
    let root = parse_json_body(body)?;
    if let Some(obj) = root.as_object() {
        check_api_result(obj)?;
    }

    let mut out = Vec::new();
    let container = match &root {
        Value::Array(arr) => {
            parse_home_news_entries(arr, false, &mut out)?;
            return Ok(out);
        }
        Value::Object(obj) => obj,
        _ => {
            return Err(InfoExtrasError::UnexpectedStructure(
                "home news section payload must be a JSON array or object".to_owned(),
            ));
        }
    };

    let target_obj = match container.get("object") {
        Some(Value::Array(arr)) => {
            parse_home_news_entries(arr, false, &mut out)?;
            return Ok(out);
        }
        Some(Value::Object(inner)) => inner,
        Some(Value::Null) | None => container,
        Some(_) => {
            return Err(InfoExtrasError::UnexpectedStructure(
                "home news section `object` field must be an object or array".to_owned(),
            ));
        }
    };

    let mut found_list = false;
    if let Some(pinned) = target_obj.get("zdList") {
        let arr = pinned.as_array().ok_or_else(|| {
            InfoExtrasError::UnexpectedStructure(
                "home news section `zdList` must be a JSON array".to_owned(),
            )
        })?;
        parse_home_news_entries(arr, true, &mut out)?;
        found_list = true;
    }

    for key in ["dataList", "resultsList", "list", "rows", "data"] {
        if let Some(val) = target_obj.get(key) {
            let arr = val.as_array().ok_or_else(|| {
                InfoExtrasError::UnexpectedStructure(format!(
                    "home news section `{key}` must be a JSON array"
                ))
            })?;
            parse_home_news_entries(arr, false, &mut out)?;
            found_list = true;
            break;
        }
    }

    if !found_list {
        return Err(InfoExtrasError::UnexpectedStructure(
            "home news section payload does not contain a recognizable item list".to_owned(),
        ));
    }

    Ok(out)
}

/// Parses the like-status response from `/b/info/gxfw_fg/common/isLike/XXFB/{xxid}`.
///
/// Returns `Ok(true)` when `msg == "是"` and `Ok(false)` when `msg == "否"`.
pub fn parse_news_is_like(body: &str) -> Result<bool, InfoExtrasError> {
    let root = parse_json_body(body)?;
    let obj = root.as_object().ok_or_else(|| {
        InfoExtrasError::UnexpectedStructure("isLike response must be a JSON object".to_owned())
    })?;
    check_api_result(obj)?;

    let raw_msg = obj
        .get("msg")
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or(InfoExtrasError::MissingField {
            context: "isLike",
            field: "msg",
        })?;

    match raw_msg {
        "是" => Ok(true),
        "否" => Ok(false),
        other => Err(InfoExtrasError::InvalidFieldValue {
            context: "isLike",
            field: "msg",
            detail: format!("expected `是` or `否`, got `{other}`"),
        }),
    }
}

/// Parses EasyUI `{ total, rows: [...] }` self-print application lists.
///
/// `kind` must be `"transcript"` or `"enrollment"`.
pub fn parse_self_print_applications(
    body: &str,
    kind: &str,
) -> Result<Vec<SelfPrintApplication>, InfoExtrasError> {
    let normalized_kind = match kind.trim().to_ascii_lowercase().as_str() {
        "transcript" => "transcript",
        "enrollment" => "enrollment",
        _ => return Err(InfoExtrasError::InvalidSelfPrintKind(kind.to_owned())),
    };

    let root = parse_json_body(body)?;
    let obj = root.as_object().ok_or_else(|| {
        InfoExtrasError::UnexpectedStructure(
            "self-print EasyUI response must be a JSON object".to_owned(),
        )
    })?;
    check_api_result(obj)?;

    let rows = obj
        .get("rows")
        .ok_or(InfoExtrasError::MissingField {
            context: "self-print EasyUI payload",
            field: "rows",
        })?
        .as_array()
        .ok_or_else(|| {
            InfoExtrasError::UnexpectedStructure(
                "self-print EasyUI `rows` field must be a JSON array".to_owned(),
            )
        })?;

    let mut out = Vec::with_capacity(rows.len());
    for entry in rows {
        let row = entry.as_object().ok_or_else(|| {
            InfoExtrasError::UnexpectedStructure(
                "self-print application row must be a JSON object".to_owned(),
            )
        })?;
        let id = required_str(row, "self-print application", "sqid", &["sqid", "id"])?;
        let title_or_type = optional_str(
            row,
            &[
                "cjdlxmc",
                "zmlxmc",
                "dywjlx",
                "lxmc",
                "title_or_type",
                "title",
                "type",
                "mc",
                "cjdlx",
                "zmlx",
            ],
        );
        let status = optional_str(
            row,
            &["sqztmc", "shztmc", "dyztmc", "ztmc", "status", "zt", "sqzt"],
        );
        let created_at = optional_str(
            row,
            &[
                "sqsj",
                "cjsj",
                "created_at",
                "createTime",
                "tjsj",
                "dysj",
            ],
        );
        let copies = parse_optional_u32(
            row,
            "self-print application",
            "copies",
            &["dyfs", "fs", "copies", "sl"],
        )?;

        let explicit_download = optional_str(
            row,
            &["download_path", "downloadPath", "pdfUrl", "dzcjdUrl"],
        );
        let download_path = if !explicit_download.is_empty() {
            Some(explicit_download)
        } else if normalized_kind == "transcript" {
            Some(format!("{ZHJW_SELF_PRINT_PDF_PREFIX}{id}"))
        } else {
            None
        };

        out.push(SelfPrintApplication {
            id,
            kind: normalized_kind.to_owned(),
            title_or_type,
            status,
            created_at,
            copies,
            download_path,
        });
    }

    Ok(out)
}

/// Parses graduate academic progress HTML (`pyhj.v_pyhj_bss_jbxx.do?m=ssxx`)
/// into strictly read-only sections, stripping modify/delete links and action controls.
pub fn parse_graduate_progress_html(html: &str) -> Result<GraduateProgressOverview, InfoExtrasError> {
    if html.trim().is_empty() {
        return Err(InfoExtrasError::EmptyBody);
    }

    let document = Html::parse_document(html);
    let table_sel = Selector::parse("table").expect("valid static selector");
    let caption_sel = Selector::parse("caption").expect("valid static selector");
    let tr_sel = Selector::parse("tr").expect("valid static selector");
    let cell_sel = Selector::parse("th, td").expect("valid static selector");

    let mut sections = Vec::new();
    let mut saw_table = false;

    for table in document.select(&table_sel) {
        // Skip outer layout wrapper tables that contain nested data tables.
        if table.select(&table_sel).any(|nested| nested.id() != table.id()) {
            continue;
        }
        saw_table = true;

        let mut title = table
            .select(&caption_sel)
            .next()
            .map(|c| extract_readonly_text(c))
            .filter(|s| !s.is_empty());

        let tr_elements: Vec<ElementRef<'_>> = table.select(&tr_sel).collect();
        if tr_elements.is_empty() {
            continue;
        }

        let mut start_row_idx = 0usize;

        // Many zhjw tables place the section title in a single spanning first row.
        if title.is_none() && tr_elements.len() > 1 {
            let first_cells: Vec<ElementRef<'_>> = tr_elements[0].select(&cell_sel).collect();
            if first_cells.len() == 1 && is_banner_title_cell(first_cells[0]) {
                let candidate = extract_readonly_text(first_cells[0]);
                if !candidate.is_empty() && !is_empty_state_label(&candidate) {
                    title = Some(candidate);
                    start_row_idx = 1;
                }
            }
        }

        if title.is_none() {
            title = find_preceding_section_title(table);
        }

        let mut action_col_indices: HashSet<usize> = HashSet::new();
        let mut rows: Vec<Vec<String>> = Vec::new();

        for (offset, tr) in tr_elements[start_row_idx..].iter().enumerate() {
            let cells: Vec<ElementRef<'_>> = tr.select(&cell_sel).collect();
            if cells.is_empty() {
                continue;
            }

            if offset == 0 {
                for (col_idx, cell) in cells.iter().enumerate() {
                    let raw_text = normalize_whitespace(&cell.text().collect::<Vec<_>>().join(" "));
                    if is_action_column_header(&raw_text) {
                        action_col_indices.insert(col_idx);
                    }
                }
            }

            let mut cleaned_row = Vec::with_capacity(cells.len());
            for (col_idx, cell) in cells.iter().enumerate() {
                if action_col_indices.contains(&col_idx) {
                    continue;
                }
                let (text, had_action_control) = extract_cell_readonly_text(*cell);
                if had_action_control && text.is_empty() {
                    continue;
                }
                cleaned_row.push(text);
            }

            if cleaned_row.iter().any(|cell| !cell.is_empty()) {
                rows.push(cleaned_row);
            }
        }

        if !rows.is_empty() {
            let section_title =
                title.unwrap_or_else(|| format!("Section {}", sections.len() + 1));
            sections.push(GraduateProgressSection {
                title: section_title,
                rows,
            });
        }
    }

    if !saw_table || sections.is_empty() {
        return Err(InfoExtrasError::InvalidHtml(
            "no readable graduate progress tables found".to_owned(),
        ));
    }

    Ok(GraduateProgressOverview { sections })
}

/// Extracts and sanitizes the filename from an HTTP `Content-Disposition`
/// header (supporting both RFC 5987 `filename*=UTF-8''...` and quoted/unquoted
/// `filename=...`). Path separators and control characters are rejected.
pub fn parse_content_disposition_filename(header: &str) -> Option<String> {
    let mut plain_name: Option<String> = None;
    for part in header.split(';') {
        let trimmed = part.trim();
        let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = raw_val.trim();
        if key == "filename*" {
            let encoded = val
                .strip_prefix("UTF-8''")
                .or_else(|| val.strip_prefix("utf-8''"))
                .unwrap_or_else(|| {
                    val.split_once("''").map(|(_, rest)| rest).unwrap_or(val)
                })
                .trim_matches('"');
            let decoded = percent_decode_utf8(encoded);
            if let Some(clean) = sanitize_download_filename(&decoded) {
                return Some(clean);
            }
        } else if key == "filename" && plain_name.is_none() {
            let unquoted = val.trim_matches('"').trim_matches('\'');
            let decoded = percent_decode_utf8(unquoted);
            plain_name = sanitize_download_filename(&decoded);
        }
    }
    plain_name
}

fn sanitize_download_filename(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 255 || trimmed.chars().any(char::is_control) {
        return None;
    }
    // Strip any directory prefix sent by legacy servers.
    let leaf = trimmed
        .rsplit(['/', '\\'])
        .next()
        .map(str::trim)
        .unwrap_or("");
    if leaf.is_empty() || leaf == "." || leaf == ".." {
        return None;
    }
    Some(leaf.to_owned())
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Verifies that a downloaded free electronic transcript payload is a non-empty
/// PDF document (starts with `%PDF-`) rather than an error or login HTML page.
pub fn validate_pdf_bytes(bytes: &[u8]) -> Result<(), InfoExtrasError> {
    if bytes.is_empty() {
        return Err(InfoExtrasError::EmptyBody);
    }
    if bytes.starts_with(b"%PDF-") {
        return Ok(());
    }
    Err(InfoExtrasError::UnexpectedStructure(
        "downloaded self-print transcript payload is not a valid PDF document".to_owned(),
    ))
}

/// Parses the graduate English transcript HTML page from
/// [`ZHJW_ENGLISH_TRANSCRIPT_PATH`] (`/cj.cjCjbAll.do?m=yjs_cjdcx&cjdlx=yw`)
/// into the shared [`crate::registrar_academic::RegistrarGradeReport`] struct.
pub fn parse_graduate_english_transcript_html(
    html: &str,
) -> Result<crate::registrar_academic::RegistrarGradeReport, InfoExtrasError> {
    if html.trim().is_empty() {
        return Err(InfoExtrasError::EmptyBody);
    }
    let lower = html.to_ascii_lowercase();
    if lower.contains("id.tsinghua.edu.cn")
        || lower.contains("请重新登录")
        || lower.contains("session expired")
        || lower.contains("用户登录")
    {
        return Err(InfoExtrasError::InvalidHtml(
            "transcript response appears to be a login or session-expired page".to_owned(),
        ));
    }

    let document = Html::parse_document(html);
    let table_sel = Selector::parse("table").expect("static selector");
    let tr_sel = Selector::parse("tr").expect("static selector");
    let cell_sel = Selector::parse("th, td").expect("static selector");

    let mut courses: Vec<crate::registrar_academic::RegistrarCourseGrade> = Vec::new();
    let mut found_grade_table = false;

    for table in document.select(&table_sel) {
        let mut rows: Vec<Vec<String>> = Vec::new();
        for tr in table.select(&tr_sel) {
            let cells: Vec<String> = tr
                .select(&cell_sel)
                .map(|c| {
                    c.text()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect();
            if !cells.is_empty() {
                rows.push(cells);
            }
        }
        if rows.len() < 2 {
            continue;
        }

        // Locate header row binding course name, credit, grade, optional grade point, and semester.
        let mut header_match: Option<(usize, usize, usize, usize, Option<usize>, Option<usize>)> =
            None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_name = None;
            let mut col_credit = None;
            let mut col_grade = None;
            let mut col_gp = None;
            let mut col_sem = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_name.is_none()
                    && (norm.contains("course name")
                        || norm.contains("course title")
                        || norm == "course"
                        || norm.contains("课程名"))
                {
                    col_name = Some(c);
                } else if col_credit.is_none()
                    && (norm == "credit"
                        || norm == "credits"
                        || norm.contains("credit")
                        || norm.contains("学分"))
                {
                    col_credit = Some(c);
                } else if col_gp.is_none()
                    && (norm.contains("grade point")
                        || norm == "gp"
                        || norm == "gpa"
                        || norm.contains("绩点"))
                {
                    col_gp = Some(c);
                } else if col_grade.is_none()
                    && (norm == "grade"
                        || norm == "score"
                        || norm == "mark"
                        || norm.contains("成绩"))
                {
                    col_grade = Some(c);
                } else if col_sem.is_none()
                    && (norm.contains("semester")
                        || norm.contains("term")
                        || norm.contains("academic year")
                        || norm.contains("学年")
                        || norm.contains("学期"))
                {
                    col_sem = Some(c);
                }
            }

            if let (Some(cn), Some(cc), Some(cg)) = (col_name, col_credit, col_grade) {
                header_match = Some((idx, cn, cc, cg, col_gp, col_sem));
                break;
            }
        }

        let Some((header_idx, col_name, col_credit, col_grade, col_gp, col_sem)) = header_match
        else {
            continue;
        };

        found_grade_table = true;
        let required_min_cols = col_name.max(col_credit).max(col_grade) + 1;

        for row in rows.iter().skip(header_idx + 1) {
            if row.len() < required_min_cols {
                continue;
            }
            let course_name = row[col_name].trim();
            let credit_str = row[col_credit].trim();
            let grade = row[col_grade].trim();

            if course_name.is_empty() || grade.is_empty() {
                continue;
            }
            // Skip summary/total rows (e.g. "Total Credits", "GPA").
            let name_lower = course_name.to_ascii_lowercase();
            if name_lower.starts_with("total")
                || name_lower.starts_with("gpa")
                || name_lower.contains("合计")
                || name_lower.contains("总计")
            {
                continue;
            }
            let Ok(credit) = credit_str.parse::<f64>() else {
                continue;
            };
            if !credit.is_finite() || credit < 0.0 {
                continue;
            }

            let grade_point = col_gp
                .and_then(|c| row.get(c))
                .map(|s| s.trim())
                .filter(|s| {
                    !s.is_empty()
                        && !matches!(
                            s.to_ascii_uppercase().as_str(),
                            "-" | "—" | "–" | "－" | "N/A" | "NA" | "N.A."
                        )
                })
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0);

            let semester = col_sem
                .and_then(|c| row.get(c))
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();

            courses.push(crate::registrar_academic::RegistrarCourseGrade {
                course_name: course_name.to_owned(),
                credit,
                grade: grade.to_owned(),
                grade_point,
                semester,
            });
        }
    }

    if !found_grade_table {
        return Err(InfoExtrasError::InvalidHtml(
            "graduate English transcript HTML did not contain a recognizable grade table"
                .to_owned(),
        ));
    }

    Ok(crate::registrar_academic::RegistrarGradeReport {
        stage: crate::protocol::AcademicStage::Graduate,
        undergraduate_report: None,
        courses,
    })
}

fn validate_identifier<'a>(
    raw: &'a str,
    context: &'static str,
    field: &'static str,
) -> Result<&'a str, InfoExtrasError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(InfoExtrasError::MissingField { context, field });
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#' | '&'))
    {
        return Err(InfoExtrasError::InvalidFieldValue {
            context,
            field,
            detail: "contains forbidden URL path/query characters".to_owned(),
        });
    }
    Ok(trimmed)
}

fn parse_json_body(body: &str) -> Result<Value, InfoExtrasError> {
    if body.trim().is_empty() {
        return Err(InfoExtrasError::EmptyBody);
    }
    serde_json::from_str(body).map_err(|err| InfoExtrasError::InvalidJson(err.to_string()))
}

fn check_api_result(obj: &Map<String, Value>) -> Result<(), InfoExtrasError> {
    if let Some(result) = obj.get("result").and_then(Value::as_str) {
        let trimmed = result.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("success") {
            let message = obj
                .get("msg")
                .or_else(|| obj.get("message"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            return Err(InfoExtrasError::ApiFailure {
                result: trimmed.to_owned(),
                message,
            });
        }
    }
    if let Some(false) = obj.get("success").and_then(Value::as_bool) {
        let message = obj
            .get("msg")
            .or_else(|| obj.get("message"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        return Err(InfoExtrasError::ApiFailure {
            result: "false".to_owned(),
            message,
        });
    }
    Ok(())
}

fn extract_item_array<'a>(
    root: &'a Value,
    context: &'static str,
    candidate_keys: &[&str],
) -> Result<&'a Vec<Value>, InfoExtrasError> {
    match root {
        Value::Array(arr) => Ok(arr),
        Value::Object(obj) => {
            check_api_result(obj)?;
            for key in candidate_keys {
                if let Some(val) = obj.get(*key) {
                    if let Some(arr) = val.as_array() {
                        return Ok(arr);
                    }
                    if let Some(inner) = val.as_object() {
                        for inner_key in candidate_keys {
                            if let Some(arr) = inner.get(*inner_key).and_then(Value::as_array) {
                                return Ok(arr);
                            }
                        }
                    }
                }
            }
            Err(InfoExtrasError::UnexpectedStructure(format!(
                "{context} payload does not contain an array under any expected key"
            )))
        }
        _ => Err(InfoExtrasError::UnexpectedStructure(format!(
            "{context} payload must be a JSON array or object"
        ))),
    }
}

fn parse_home_news_entries(
    entries: &[Value],
    force_pinned: bool,
    out: &mut Vec<InfoHomeNewsItem>,
) -> Result<(), InfoExtrasError> {
    for entry in entries {
        let obj = entry.as_object().ok_or_else(|| {
            InfoExtrasError::UnexpectedStructure(
                "home news entry must be a JSON object".to_owned(),
            )
        })?;
        let id = required_str(obj, "home news item", "xxid", &["xxid", "id"])?;
        let title = required_str(
            obj,
            "home news item",
            "bt_show",
            &["bt_show", "bt", "title"],
        )?;
        let published_at = optional_str(obj, &["fbsj", "time", "publishTime", "cjsj"]);
        let department = optional_str(obj, &["lydw", "fbdw", "dwmc", "department"]);
        let url = optional_str(obj, &["url", "link", "href", "lj"]);
        let is_pinned = force_pinned || parse_pinned_flag(obj);

        out.push(InfoHomeNewsItem {
            id,
            title,
            published_at,
            department,
            url,
            is_pinned,
        });
    }
    Ok(())
}

fn parse_pinned_flag(obj: &Map<String, Value>) -> bool {
    for key in ["is_pinned", "isPinned", "isTop", "is_top", "sfzd", "zd"] {
        if let Some(val) = obj.get(key) {
            match val {
                Value::Bool(b) => return *b,
                Value::Number(n) => return n.as_i64().unwrap_or(0) != 0,
                Value::String(s) => {
                    let t = s.trim();
                    return matches!(
                        t.to_ascii_lowercase().as_str(),
                        "1" | "true" | "y" | "yes"
                    ) || t == "是";
                }
                _ => {}
            }
        }
    }
    false
}

fn value_as_trimmed_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn required_str(
    obj: &Map<String, Value>,
    context: &'static str,
    canonical_field: &'static str,
    keys: &[&str],
) -> Result<String, InfoExtrasError> {
    for key in keys {
        if let Some(val) = obj.get(*key).and_then(value_as_trimmed_string) {
            return Ok(val);
        }
    }
    Err(InfoExtrasError::MissingField {
        context,
        field: canonical_field,
    })
}

fn optional_str(obj: &Map<String, Value>, keys: &[&str]) -> String {
    for key in keys {
        if let Some(val) = obj.get(*key).and_then(value_as_trimmed_string) {
            return val;
        }
    }
    String::new()
}

fn parse_optional_u32(
    obj: &Map<String, Value>,
    context: &'static str,
    field: &'static str,
    keys: &[&str],
) -> Result<u32, InfoExtrasError> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            match val {
                Value::Null => return Ok(0),
                Value::Number(n) => {
                    let parsed = n.as_u64().ok_or_else(|| InfoExtrasError::InvalidFieldValue {
                        context,
                        field,
                        detail: format!("negative or non-integer number `{n}`"),
                    })?;
                    return u32::try_from(parsed).map_err(|_| InfoExtrasError::InvalidFieldValue {
                        context,
                        field,
                        detail: format!("integer `{parsed}` out of u32 range"),
                    });
                }
                Value::String(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        return Ok(0);
                    }
                    return trimmed
                        .parse::<u32>()
                        .map_err(|err| InfoExtrasError::InvalidFieldValue {
                            context,
                            field,
                            detail: format!("cannot parse `{trimmed}` as u32: {err}"),
                        });
                }
                other => {
                    return Err(InfoExtrasError::InvalidFieldValue {
                        context,
                        field,
                        detail: format!("unexpected JSON value `{other}`"),
                    });
                }
            }
        }
    }
    Ok(0)
}

fn is_banner_title_cell(cell: ElementRef<'_>) -> bool {
    let elem = cell.value();
    if let Some(colspan) = elem
        .attr("colspan")
        .and_then(|v| v.trim().parse::<u32>().ok())
    {
        if colspan > 1 {
            return true;
        }
    }
    if elem.name().eq_ignore_ascii_case("th") {
        return true;
    }
    if let Some(class) = elem.attr("class") {
        let lower = class.to_ascii_lowercase();
        if lower.contains("title") || lower.contains("head") || lower.contains("caption") {
            return true;
        }
    }
    false
}

fn is_empty_state_label(text: &str) -> bool {
    matches!(text, "暂无数据" | "无数据" | "无记录" | "暂无记录" | "没有记录")
}

fn is_action_column_header(text: &str) -> bool {
    matches!(
        text.trim(),
        "操作" | "操作栏" | "相关操作" | "Operation" | "Action" | "Actions"
    )
}

fn find_preceding_section_title(table: ElementRef<'_>) -> Option<String> {
    if let Some(title) = find_title_in_prev_siblings(table) {
        return Some(title);
    }
    if let Some(parent) = table.parent().and_then(ElementRef::wrap) {
        if let Some(title) = find_title_in_prev_siblings(parent) {
            return Some(title);
        }
    }
    None
}

fn find_title_in_prev_siblings(el: ElementRef<'_>) -> Option<String> {
    let mut cursor = el.prev_sibling();
    while let Some(node) = cursor {
        if let Some(sib) = ElementRef::wrap(node) {
            let tag = sib.value().name();
            if tag.eq_ignore_ascii_case("table") {
                return None;
            }
            let is_heading_tag = matches!(
                tag.to_ascii_lowercase().as_str(),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "legend"
            );
            let has_title_class = sib.value().attr("class").is_some_and(|c| {
                let lower = c.to_ascii_lowercase();
                lower.contains("title")
                    || lower.contains("head")
                    || lower.contains("caption")
                    || lower.contains("section")
            });
            if is_heading_tag || has_title_class {
                let text = extract_readonly_text(sib);
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
        cursor = node.prev_sibling();
    }
    None
}

fn extract_readonly_text(el: ElementRef<'_>) -> String {
    extract_cell_readonly_text(el).0
}

fn extract_cell_readonly_text(el: ElementRef<'_>) -> (String, bool) {
    let mut buf = String::new();
    let mut had_action_control = false;
    collect_readonly_text(el, &mut buf, &mut had_action_control);
    (normalize_whitespace(&buf), had_action_control)
}

fn collect_readonly_text(el: ElementRef<'_>, out: &mut String, had_action_control: &mut bool) {
    for child in el.children() {
        match child.value() {
            Node::Text(text) => {
                out.push_str(text);
                out.push(' ');
            }
            Node::Element(elem) => {
                let tag = elem.name().to_ascii_lowercase();
                if matches!(tag.as_str(), "script" | "style" | "noscript") {
                    continue;
                }
                if matches!(tag.as_str(), "button" | "input" | "select" | "textarea") {
                    *had_action_control = true;
                    continue;
                }
                if let Some(child_ref) = ElementRef::wrap(child) {
                    if tag == "a" && is_action_link(child_ref) {
                        *had_action_control = true;
                        continue;
                    }
                    collect_readonly_text(child_ref, out, had_action_control);
                }
            }
            _ => {}
        }
    }
}

fn is_action_link(anchor: ElementRef<'_>) -> bool {
    let elem = anchor.value();
    if elem.attr("onclick").is_some() {
        return true;
    }
    if let Some(href) = elem.attr("href") {
        let lower = href.trim().to_ascii_lowercase();
        if lower.starts_with("javascript:")
            || lower.contains("delete")
            || lower.contains("del_")
            || lower.contains("=del")
            || lower.contains("remove")
            || lower.contains("modify")
            || lower.contains("edit")
            || lower.contains("update")
            || lower.contains("save")
            || lower.contains("submit")
            || lower.contains("withdraw")
        {
            return true;
        }
    }
    let text = normalize_whitespace(&anchor.text().collect::<Vec<_>>().join(" "));
    matches!(
        text.as_str(),
        "修改"
            | "删除"
            | "编辑"
            | "添加"
            | "新增"
            | "提交"
            | "撤销"
            | "撤回"
            | "保存"
            | "取消"
            | "打印"
            | "申请"
            | "操作"
            | "Modify"
            | "Delete"
            | "Edit"
            | "Remove"
    )
}

fn normalize_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        if ch.is_whitespace() || ch == '\u{00a0}' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_constants_match_expected_paths() {
        assert_eq!(NEWS_CAROUSEL_PATH, "/b/XueXiaoXinWen/json");
        assert_eq!(
            NEWS_STUDENT_CHANNELS_PATH,
            "/b/info/xxfb_fg/xnzx/lm/getLmlistByGkfw"
        );
        assert_eq!(NEWS_HOME_SECTION_PATH, "/b/info/xxfb_fg/xnzx/getindex");
        assert_eq!(NEWS_ATTACHMENT_DOWNLOAD_PATH, "/f/wj/openNewWindow");
        assert_eq!(NEWS_IS_LIKE_PREFIX, "/b/info/gxfw_fg/common/isLike/XXFB");
        assert_eq!(NEWS_ADD_LIKE_PREFIX, "/b/info/gxfw_fg/common/addLike/XXFB");
        assert_eq!(NEWS_DEL_LIKE_PREFIX, "/b/info/gxfw_fg/common/delLike/XXFB");
        assert_eq!(ZHJW_GRAD_EXAMS_PATH, "/jxmh.do?m=yjs_ksSearch");
        assert_eq!(
            ZHJW_ENGLISH_TRANSCRIPT_PATH,
            "/cj.cjCjbAll.do?m=yjs_cjdcx&cjdlx=yw"
        );
        assert_eq!(ZHJW_GRAD_PROGRESS_PATH, "/pyhj.v_pyhj_bss_jbxx.do?m=ssxx");
        assert_eq!(
            ZHJW_SELF_PRINT_TRANSCRIPT_JSON_PATH,
            "/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do?cm=loadJsonData"
        );
        assert_eq!(
            ZHJW_SELF_PRINT_ENROLLMENT_JSON_PATH,
            "/cjddyb.v_zzfw_zdzm_yjsdysq_yjs.do?cm=loadJsonData"
        );
        assert_eq!(
            ZHJW_SELF_PRINT_PDF_PREFIX,
            "/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do?cm=download_yjsdzcjd_mf&sqid="
        );
    }

    #[test]
    fn path_builders_validate_identifiers() {
        assert_eq!(
            news_attachment_download_path("wj_123").unwrap(),
            "/f/wj/openNewWindow?fileId=wj_123"
        );
        assert_eq!(
            news_is_like_path("xx001").unwrap(),
            "/b/info/gxfw_fg/common/isLike/XXFB/xx001"
        );
        assert_eq!(
            news_add_like_path("xx001").unwrap(),
            "/b/info/gxfw_fg/common/addLike/XXFB/xx001"
        );
        assert_eq!(
            news_del_like_path("xx001").unwrap(),
            "/b/info/gxfw_fg/common/delLike/XXFB/xx001"
        );
        assert_eq!(
            self_print_pdf_download_path("9988").unwrap(),
            "/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do?cm=download_yjsdzcjd_mf&sqid=9988"
        );
        assert!(matches!(
            news_is_like_path("  "),
            Err(InfoExtrasError::MissingField { field: "xxid", .. })
        ));
        assert!(matches!(
            news_attachment_download_path("../etc/passwd"),
            Err(InfoExtrasError::InvalidFieldValue {
                field: "fileId",
                ..
            })
        ));
    }

    #[test]
    fn parse_campus_headlines_supports_array_and_envelope() {
        let array_json = r#"[
            {
                "title": "清华大学举行校庆大会",
                "url": "https://www.tsinghua.edu.cn/info/1182/10001.htm",
                "imgUrl": "/__local/a/b/hero.jpg",
                "summary": "师生校友共庆建校周年。"
            },
            {
                "title": "春季学期学术论坛开幕",
                "url": "/info/1182/10002.htm"
            }
        ]"#;

        let items = parse_campus_headlines(array_json).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0],
            CampusHeadlineItem {
                title: "清华大学举行校庆大会".to_owned(),
                url: "https://www.tsinghua.edu.cn/info/1182/10001.htm".to_owned(),
                image_url: "/__local/a/b/hero.jpg".to_owned(),
                summary: "师生校友共庆建校周年。".to_owned(),
            }
        );
        assert_eq!(items[1].image_url, "");
        assert_eq!(items[1].summary, "");

        let envelope_json = r#"{
            "result": "success",
            "object": [
                {
                    "bt": "科研新突破",
                    "href": "/news/42",
                    "image_url": "/img/42.png",
                    "digest": "重要进展"
                }
            ]
        }"#;
        let wrapped = parse_campus_headlines(envelope_json).unwrap();
        assert_eq!(wrapped.len(), 1);
        assert_eq!(wrapped[0].title, "科研新突破");
        assert_eq!(wrapped[0].url, "/news/42");
    }

    #[test]
    fn parse_campus_headlines_rejects_empty_and_missing_fields() {
        assert_eq!(parse_campus_headlines("  "), Err(InfoExtrasError::EmptyBody));
        assert!(matches!(
            parse_campus_headlines("not json"),
            Err(InfoExtrasError::InvalidJson(_))
        ));
        assert!(matches!(
            parse_campus_headlines(r#"[{"title":"Missing URL"}]"#),
            Err(InfoExtrasError::MissingField { field: "url", .. })
        ));
        assert!(matches!(
            parse_campus_headlines(r#"{"result":"error","msg":"denied"}"#),
            Err(InfoExtrasError::ApiFailure { .. })
        ));
    }

    #[test]
    fn parse_student_news_channels_reads_expected_fields() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "lmid": "LM_BG",
                    "mc": "办公通知",
                    "mc_en": "Office Notices",
                    "lmlxm": "01"
                },
                {
                    "lmid": 202,
                    "mc": "学术讲座",
                    "mc_en": null,
                    "lmlxm": "02"
                }
            ]
        }"#;

        let channels = parse_student_news_channels(body).unwrap();
        assert_eq!(
            channels,
            vec![
                InfoStudentNewsChannel {
                    id: "LM_BG".to_owned(),
                    name: "办公通知".to_owned(),
                    name_en: "Office Notices".to_owned(),
                    channel_type: "01".to_owned(),
                },
                InfoStudentNewsChannel {
                    id: "202".to_owned(),
                    name: "学术讲座".to_owned(),
                    name_en: String::new(),
                    channel_type: "02".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn parse_student_news_channels_rejects_malformed_items() {
        assert!(matches!(
            parse_student_news_channels(r#"{"result":"success","object":[{"mc":"缺少ID"}]}"#),
            Err(InfoExtrasError::MissingField { field: "lmid", .. })
        ));
        assert!(matches!(
            parse_student_news_channels(r#"{"result":"success","other":[]}"#),
            Err(InfoExtrasError::UnexpectedStructure(_))
        ));
    }

    #[test]
    fn parse_home_news_section_handles_pinned_and_regular_items() {
        let body = r#"{
            "result": "success",
            "object": {
                "zdList": [
                    {
                        "xxid": "1001",
                        "bt_show": "【置顶】春季选课通知",
                        "bt": "春季选课通知",
                        "fbsj": "2026-02-20 09:00",
                        "lydw": "教务处",
                        "url": "/b/info/xxfb_fg/xnzx/template/detail?xxid=1001"
                    }
                ],
                "dataList": [
                    {
                        "xxid": "1002",
                        "bt": "图书馆延长开放时间",
                        "time": "2026-02-21",
                        "lydw": "图书馆",
                        "sfzd": "0"
                    },
                    {
                        "xxid": "1003",
                        "bt_show": "重要安全提示",
                        "fbsj": "2026-02-22",
                        "lydw": "保卫处",
                        "isTop": "1"
                    }
                ]
            }
        }"#;

        let items = parse_home_news_section(body).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].id, "1001");
        assert_eq!(items[0].title, "【置顶】春季选课通知");
        assert!(items[0].is_pinned);
        assert_eq!(items[1].id, "1002");
        assert_eq!(items[1].title, "图书馆延长开放时间");
        assert_eq!(items[1].published_at, "2026-02-21");
        assert!(!items[1].is_pinned);
        assert_eq!(items[2].id, "1003");
        assert!(items[2].is_pinned);
    }

    #[test]
    fn parse_home_news_section_rejects_missing_list_or_required_fields() {
        assert!(matches!(
            parse_home_news_section(r#"{"result":"success","object":{}}"#),
            Err(InfoExtrasError::UnexpectedStructure(_))
        ));
        assert!(matches!(
            parse_home_news_section(r#"[{"xxid":"1"}]"#),
            Err(InfoExtrasError::MissingField {
                field: "bt_show",
                ..
            })
        ));
    }

    #[test]
    fn parse_news_is_like_decodes_yes_no_and_errors() {
        assert!(parse_news_is_like(r#"{"result":"success","msg":"是"}"#).unwrap());
        assert!(!parse_news_is_like(r#"{"result":"success","msg":"否"}"#).unwrap());
        assert!(matches!(
            parse_news_is_like(r#"{"result":"success","msg":"maybe"}"#),
            Err(InfoExtrasError::InvalidFieldValue { field: "msg", .. })
        ));
        assert!(matches!(
            parse_news_is_like(r#"{"result":"success"}"#),
            Err(InfoExtrasError::MissingField { field: "msg", .. })
        ));
        assert!(matches!(
            parse_news_is_like(r#"{"result":"fail","msg":"未登录"}"#),
            Err(InfoExtrasError::ApiFailure { .. })
        ));
    }

    #[test]
    fn parse_self_print_applications_parses_transcript_and_enrollment() {
        let transcript_body = r#"{
            "total": 1,
            "rows": [
                {
                    "sqid": "SQ2026001",
                    "cjdlxmc": "研究生英文成绩单",
                    "sqztmc": "已生成",
                    "sqsj": "2026-03-01 10:30:00",
                    "dyfs": "2"
                }
            ]
        }"#;

        let transcript_apps =
            parse_self_print_applications(transcript_body, "transcript").unwrap();
        assert_eq!(
            transcript_apps,
            vec![SelfPrintApplication {
                id: "SQ2026001".to_owned(),
                kind: "transcript".to_owned(),
                title_or_type: "研究生英文成绩单".to_owned(),
                status: "已生成".to_owned(),
                created_at: "2026-03-01 10:30:00".to_owned(),
                copies: 2,
                download_path: Some(
                    "/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do?cm=download_yjsdzcjd_mf&sqid=SQ2026001"
                        .to_owned()
                ),
            }]
        );

        let enrollment_body = r#"{
            "total": 1,
            "rows": [
                {
                    "sqid": 8802,
                    "zmlxmc": "中文在读证明",
                    "shztmc": "审核通过",
                    "cjsj": "2026-03-02",
                    "dyfs": 1
                }
            ]
        }"#;
        let enrollment_apps =
            parse_self_print_applications(enrollment_body, "enrollment").unwrap();
        assert_eq!(enrollment_apps.len(), 1);
        assert_eq!(enrollment_apps[0].id, "8802");
        assert_eq!(enrollment_apps[0].kind, "enrollment");
        assert_eq!(enrollment_apps[0].copies, 1);
        assert_eq!(enrollment_apps[0].download_path, None);
    }

    #[test]
    fn parse_self_print_applications_rejects_bad_kind_and_payloads() {
        assert!(matches!(
            parse_self_print_applications(r#"{"total":0,"rows":[]}"#, "diploma"),
            Err(InfoExtrasError::InvalidSelfPrintKind(_))
        ));
        assert!(matches!(
            parse_self_print_applications(r#"{"total":0}"#, "transcript"),
            Err(InfoExtrasError::MissingField { field: "rows", .. })
        ));
        assert!(matches!(
            parse_self_print_applications(
                r#"{"total":1,"rows":[{"sqid":"1","dyfs":"abc"}]}"#,
                "transcript"
            ),
            Err(InfoExtrasError::InvalidFieldValue {
                field: "copies",
                ..
            })
        ));
    }

    #[test]
    fn parse_graduate_progress_html_extracts_sections_and_strips_actions() {
        let html = r#"<!DOCTYPE html>
        <html>
        <body>
          <div class="section">
            <h3 class="panel-title">基本信息</h3>
            <table>
              <tr><th>学号</th><td>2024310001</td><th>姓名</th><td>张三</td></tr>
              <tr><th>院系</th><td>计算机系</td><th>培养层次</th><td>博士</td></tr>
            </table>
          </div>

          <table>
            <tr><td colspan="4" class="tableTitle">学术活动</td></tr>
            <tr><th>日期</th><th>报告题目</th><th>状态</th><th>操作</th></tr>
            <tr>
              <td>2025-10-12</td>
              <td>前沿系统研讨会</td>
              <td>已通过</td>
              <td>
                <a href="javascript:modifyRow(1)">修改</a>
                <a href="/pyhj.do?m=delete&id=1">删除</a>
                <button type="button">撤销</button>
              </td>
            </tr>
          </table>

          <table>
            <caption>选题报告</caption>
            <tr><th>题目</th><th>审核状态</th></tr>
            <tr>
              <td>大规模分布式推理优化 <a href="javascript:editTopic()">修改</a></td>
              <td>通过 <input type="button" value="删除" /></td>
            </tr>
          </table>
        </body>
        </html>"#;

        let overview = parse_graduate_progress_html(html).unwrap();
        assert_eq!(overview.sections.len(), 3);

        assert_eq!(overview.sections[0].title, "基本信息");
        assert_eq!(
            overview.sections[0].rows,
            vec![
                vec!["学号", "2024310001", "姓名", "张三"],
                vec!["院系", "计算机系", "培养层次", "博士"],
            ]
        );

        assert_eq!(overview.sections[1].title, "学术活动");
        assert_eq!(
            overview.sections[1].rows,
            vec![
                vec!["日期", "报告题目", "状态"],
                vec!["2025-10-12", "前沿系统研讨会", "已通过"],
            ]
        );

        assert_eq!(overview.sections[2].title, "选题报告");
        assert_eq!(
            overview.sections[2].rows,
            vec![
                vec!["题目", "审核状态"],
                vec!["大规模分布式推理优化", "通过"],
            ]
        );
    }

    #[test]
    fn parse_graduate_progress_html_rejects_empty_and_tableless_html() {
        assert_eq!(
            parse_graduate_progress_html("   "),
            Err(InfoExtrasError::EmptyBody)
        );
        assert!(matches!(
            parse_graduate_progress_html("<html><body><p>请重新登录</p></body></html>"),
            Err(InfoExtrasError::InvalidHtml(_))
        ));
    }

    #[test]
    fn parse_content_disposition_filename_handles_rfc5987_and_quoted() {
        assert_eq!(
            parse_content_disposition_filename(
                "attachment; filename=\"notice.docx\"; filename*=UTF-8''%E9%80%9A%E7%9F%A5.docx"
            ),
            Some("通知.docx".to_owned())
        );
        assert_eq!(
            parse_content_disposition_filename("attachment; filename=\"report_2026.xlsx\""),
            Some("report_2026.xlsx".to_owned())
        );
        assert_eq!(
            parse_content_disposition_filename("attachment; filename=\"../../etc/passwd\""),
            Some("passwd".to_owned())
        );
        assert_eq!(
            parse_content_disposition_filename("attachment; filename=\"..\""),
            None
        );
    }

    #[test]
    fn validate_pdf_bytes_accepts_pdf_and_rejects_html() {
        assert!(validate_pdf_bytes(b"%PDF-1.7\n...").is_ok());
        assert_eq!(validate_pdf_bytes(b""), Err(InfoExtrasError::EmptyBody));
        assert!(matches!(
            validate_pdf_bytes(b"<html><body>Login</body></html>"),
            Err(InfoExtrasError::UnexpectedStructure(_))
        ));
    }

    #[test]
    fn parse_graduate_english_transcript_html_parses_courses_and_skips_summary() {
        let html = r#"
        <html><body>
          <table cellspacing="1">
            <tr>
              <th>Course No.</th>
              <th>Course Name</th>
              <th>Credit</th>
              <th>Grade</th>
              <th>Grade Point</th>
              <th>Semester</th>
            </tr>
            <tr>
              <td>80240013</td>
              <td>Advanced Operating Systems</td>
              <td>3.0</td>
              <td>A</td>
              <td>4.0</td>
              <td>2025-2026-1</td>
            </tr>
            <tr>
              <td>80240022</td>
              <td>Academic Ethics</td>
              <td>1.0</td>
              <td>P</td>
              <td>N/A</td>
              <td>2025-2026-1</td>
            </tr>
            <tr>
              <td colspan="2">Total Credits</td>
              <td>4.0</td>
              <td>-</td>
              <td>4.0</td>
              <td></td>
            </tr>
          </table>
        </body></html>
        "#;

        let report = parse_graduate_english_transcript_html(html).expect("english transcript");
        assert_eq!(report.stage, crate::protocol::AcademicStage::Graduate);
        assert_eq!(report.undergraduate_report, None);
        assert_eq!(report.courses.len(), 2);
        assert_eq!(report.courses[0].course_name, "Advanced Operating Systems");
        assert_eq!(report.courses[0].credit, 3.0);
        assert_eq!(report.courses[0].grade, "A");
        assert_eq!(report.courses[0].grade_point, Some(4.0));
        assert_eq!(report.courses[0].semester, "2025-2026-1");
        assert_eq!(report.courses[1].course_name, "Academic Ethics");
        assert_eq!(report.courses[1].grade, "P");
        assert_eq!(report.courses[1].grade_point, None);
    }

    #[test]
    fn parse_graduate_english_transcript_html_rejects_empty_login_and_missing_table() {
        assert_eq!(
            parse_graduate_english_transcript_html("  "),
            Err(InfoExtrasError::EmptyBody)
        );
        assert!(matches!(
            parse_graduate_english_transcript_html("<html><body>请重新登录</body></html>"),
            Err(InfoExtrasError::InvalidHtml(_))
        ));
        assert!(matches!(
            parse_graduate_english_transcript_html("<html><body><table><tr><td>No headers</td></tr></table></body></html>"),
            Err(InfoExtrasError::InvalidHtml(_))
        ));
    }
}
