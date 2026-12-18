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

use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, CONTENT_TYPE, LOCATION},
};
use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::campus_html::{self, PageClass};
use crate::transport::CampusHttpTransport;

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

/// Default direct base URL for `zhjw.cic.tsinghua.edu.cn`.
pub const DEFAULT_ZHJW_BASE_URL: &str = "https://zhjw.cic.tsinghua.edu.cn";

/// Default direct base URL for `bylx.cic.tsinghua.edu.cn`.
pub const DEFAULT_BYLX_BASE_URL: &str = "https://bylx.cic.tsinghua.edu.cn";

/// zhjw graduate all completed courses & grades table endpoint.
pub const ZHJW_ALL_COMPLETED_GRADES_PATH: &str = "/cj.cjCjbAll.do?m=yjs_yxkccj";

/// zhjw graduate student status metadata page endpoint.
pub const ZHJW_STUDENT_STATUS_INFO_PATH: &str = "/jxmh.do?m=yjs_ShowYjsXx";

/// zhjw graduate student ID photo download endpoint.
pub const ZHJW_STUDENT_PHOTO_PATH: &str = "/xsYjs.xsYjsXjb.do?m=down";

/// zhjw teacher open communication / office hour records endpoint.
pub const ZHJW_OPEN_OFFICE_HOURS_PATH: &str = "/jxmhkfjl.jxmh_kfjlsjxs.do";

/// zhjw CET-4/6 exam admission ticket info endpoint.
pub const ZHJW_CET_TICKET_INFO_PATH: &str = "/jxmhslj.v_xs_zpb.do?cm=getXsSljInfo";

/// zhjw graduate department/major curriculum & training plan endpoint.
pub const ZHJW_MAJOR_TRAINING_PLAN_PATH: &str =
    "/jhYjss.vjhYjssPyfabBs.do?m=yjsGrszzyPyfa";

/// zhjw master's thesis peer-review scores/status endpoint.
pub const ZHJW_THESIS_REVIEW_STATUS_PATH: &str = "/portal3rd.do?m=sss_lwxwps";

/// zhjw master's thesis defense status/info endpoint.
pub const ZHJW_THESIS_DEFENSE_INFO_PATH: &str = "/db.v_db_sslwxxb.do?m=ssIndex&flag=1";

/// zhjw graduation pre-application verification status endpoint.
pub const ZHJW_GRADUATION_PRE_APPLY_PATH: &str =
    "/yjsbyysq.v_yjsbyysq_xxhdb.do?cm=queryGjxx";

/// bylx graduation clearance steps & status endpoint.
pub const BYLX_GRADUATION_CLEARANCE_PATH: &str = "/lx_menu_portal3rd.jsp";

/// zhjw graduate degree application (`XWSB`) read-only checklist endpoint.
pub const ZHJW_DEGREE_APPLICATION_CHECKLIST_PATH: &str =
    "/cicmain.do?url=/cicmain.do&m=page&version=3rd&usesecureprotocol=true";

const MAX_LEGACY_HTML_BYTES: usize = 4 * 1024 * 1024;
const MAX_STUDENT_PHOTO_BYTES: usize = 10 * 1024 * 1024;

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

    #[error("invalid base URL")]
    InvalidBaseUrl,

    #[error("HTTP transport failed: {0}")]
    Transport(String),

    #[error("unexpected HTTP status {0}")]
    HttpStatus(u16),

    #[error("session expired or login required")]
    SessionExpired,

    #[error("response came from an unexpected origin or WebVPN mapping")]
    UnexpectedOrigin,

    #[error("response body exceeded maximum allowed size")]
    ResponseTooLarge,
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
        let url = optional_str(
            obj,
            &["url", "link", "href", "lj", "wzlj", "tzlj", "xxlj", "linkUrl"],
        );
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
    let items = if let Some(arr) = root
        .get("object")
        .and_then(Value::as_object)
        .and_then(|o| o.get("lmlist").or_else(|| o.get("list")).or_else(|| o.get("rows")))
        .and_then(Value::as_array)
    {
        arr
    } else if let Some(arr) = root.get("lmlist").and_then(Value::as_array) {
        arr
    } else {
        extract_item_array(
            &root,
            "student news channels",
            &["object", "data", "dataList", "list", "rows"],
        )?
    };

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

/// Normalizes semantic channel aliases (such as `"important"` or empty/`"all"`)
/// into canonical INFO `lmid` codes accepted by `/b/info/xxfb_fg/xnzx/getindex`.
pub fn normalize_home_news_channel_id(channel_id: &str) -> String {
    let trimmed = channel_id.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" | "all" | "important" | "zygg" => "LM_ZYGG".to_owned(),
        "office" | "bgtg" => "LM_BGTG".to_owned(),
        "academic" | "jwgg" => "LM_JWGG".to_owned(),
        "research" | "kytz" => "LM_KYTZ".to_owned(),
        "poster" | "hb" => "LM_HB".to_owned(),
        "student" | "xsbggg" => "LM_XSBGGG".to_owned(),
        "library" | "ttggg" => "LM_TTGGG".to_owned(),
        "career" | "byjyxx" => "LM_BYJYXX".to_owned(),
        "recruit" | "jyzpxx" => "LM_JYZPXX".to_owned(),
        _ => trimmed.to_owned(),
    }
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
        match pinned {
            Value::Array(arr) => {
                parse_home_news_entries(arr, true, &mut out)?;
                found_list = true;
            }
            Value::Null => {
                found_list = true;
            }
            _ => {
                return Err(InfoExtrasError::UnexpectedStructure(
                    "home news section `zdList` must be a JSON array".to_owned(),
                ));
            }
        }
    }

    for key in ["dataList", "resultsList", "list", "rows", "data"] {
        if let Some(val) = target_obj.get(key) {
            match val {
                Value::Array(arr) => {
                    parse_home_news_entries(arr, false, &mut out)?;
                    found_list = true;
                    break;
                }
                Value::Null => {
                    found_list = true;
                    break;
                }
                _ => {
                    return Err(InfoExtrasError::UnexpectedStructure(format!(
                        "home news section `{key}` must be a JSON array"
                    )));
                }
            }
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

// ============================================================================
// Extended zhjw / bylx Graduate Read-Only DTOs, Fetchers & Resilient Parsers
// ============================================================================

/// Generic key-value metadata pair extracted from legacy zhjw/bylx HTML pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValueField {
    pub label: String,
    pub value: String,
}

/// One completed graduate course grade row from `ZHJW_ALL_COMPLETED_GRADES_PATH`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompletedCourseGrade {
    pub semester: String,
    pub course_code: String,
    pub course_sequence: Option<String>,
    pub course_name: String,
    pub credit: f64,
    pub grade: String,
    pub grade_point: Option<f64>,
    pub course_property: Option<String>,
    pub exam_type: Option<String>,
}

/// All completed courses & grades parsed from `ZHJW_ALL_COMPLETED_GRADES_PATH`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompletedGradesReport {
    pub courses: Vec<CompletedCourseGrade>,
    pub summary_fields: Vec<KeyValueField>,
}

/// Student status metadata parsed from `ZHJW_STUDENT_STATUS_INFO_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudentStatusInfo {
    pub student_id: Option<String>,
    pub name: Option<String>,
    pub gender: Option<String>,
    pub department: Option<String>,
    pub major: Option<String>,
    pub degree_type: Option<String>,
    pub advisor: Option<String>,
    pub enrollment_date: Option<String>,
    pub expected_graduation: Option<String>,
    pub status: Option<String>,
    pub fields: Vec<KeyValueField>,
}

/// Raw student ID photo bytes and normalized MIME content-type from `ZHJW_STUDENT_PHOTO_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudentPhotoBytes {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

/// One teacher open communication / office hour record from `ZHJW_OPEN_OFFICE_HOURS_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenOfficeHourRecord {
    pub semester: Option<String>,
    pub teacher_name: String,
    pub department: Option<String>,
    pub office_time: String,
    pub location: Option<String>,
    pub topic: Option<String>,
    pub contact: Option<String>,
    pub status: Option<String>,
    pub remarks: Option<String>,
}

/// Teacher open communication / office hour listing from `ZHJW_OPEN_OFFICE_HOURS_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenOfficeHoursPage {
    pub records: Vec<OpenOfficeHourRecord>,
}

/// One CET-4/6 admission ticket record from `ZHJW_CET_TICKET_INFO_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CetTicketRecord {
    pub exam_session: Option<String>,
    pub exam_level: String,
    pub ticket_number: Option<String>,
    pub exam_date: Option<String>,
    pub exam_room: Option<String>,
    pub seat_number: Option<String>,
    pub campus: Option<String>,
    pub status: Option<String>,
    pub extra_fields: Vec<KeyValueField>,
}

/// CET-4/6 exam admission ticket information parsed from `ZHJW_CET_TICKET_INFO_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CetTicketInfo {
    pub tickets: Vec<CetTicketRecord>,
    pub fields: Vec<KeyValueField>,
    pub notice: Option<String>,
}

/// One curriculum course entry in a department/major training plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainingPlanCourse {
    pub course_code: String,
    pub course_name: String,
    pub credit: Option<f64>,
    pub hours: Option<String>,
    pub semester: Option<String>,
    pub course_category: Option<String>,
    pub required: Option<bool>,
    pub remarks: Option<String>,
}

/// One curriculum section in a major training plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainingPlanSection {
    pub title: String,
    pub courses: Vec<TrainingPlanCourse>,
    pub raw_rows: Vec<Vec<String>>,
}

/// Department/major curriculum & training plan parsed from `ZHJW_MAJOR_TRAINING_PLAN_PATH`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MajorTrainingPlan {
    pub title: Option<String>,
    pub metadata: Vec<KeyValueField>,
    pub sections: Vec<TrainingPlanSection>,
}

/// One peer-review record for a master's thesis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThesisReviewItem {
    pub reviewer_label: String,
    pub review_type: Option<String>,
    pub sent_date: Option<String>,
    pub return_date: Option<String>,
    pub score: Option<String>,
    pub conclusion: Option<String>,
    pub status: Option<String>,
    pub comments: Option<String>,
}

/// Master's thesis peer-review scores/status parsed from `ZHJW_THESIS_REVIEW_STATUS_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThesisReviewStatus {
    pub thesis_title: Option<String>,
    pub overall_status: Option<String>,
    pub metadata: Vec<KeyValueField>,
    pub reviews: Vec<ThesisReviewItem>,
}

/// Master's thesis defense status & schedule info parsed from `ZHJW_THESIS_DEFENSE_INFO_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThesisDefenseInfo {
    pub thesis_title: Option<String>,
    pub english_title: Option<String>,
    pub defense_status: Option<String>,
    pub defense_date: Option<String>,
    pub defense_location: Option<String>,
    pub committee_chair: Option<String>,
    pub secretary: Option<String>,
    pub result: Option<String>,
    pub metadata: Vec<KeyValueField>,
    pub sections: Vec<GraduateProgressSection>,
}

/// One verification item in graduation pre-application status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduationCheckItem {
    pub item: String,
    pub status: String,
    pub detail: Option<String>,
}

/// Graduation pre-application verification status parsed from `ZHJW_GRADUATION_PRE_APPLY_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduationPreApplyStatus {
    pub apply_status: Option<String>,
    pub expected_graduation_date: Option<String>,
    pub degree_type: Option<String>,
    pub verified: Option<bool>,
    pub fields: Vec<KeyValueField>,
    pub checks: Vec<GraduationCheckItem>,
}

/// One graduation clearance step from `BYLX_GRADUATION_CLEARANCE_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduationClearanceStep {
    pub step_name: String,
    pub department: Option<String>,
    pub status: String,
    pub completed: Option<bool>,
    pub handled_at: Option<String>,
    pub location_or_note: Option<String>,
}

/// Graduation clearance steps & summary parsed from `BYLX_GRADUATION_CLEARANCE_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduationClearanceStatus {
    pub student_info: Vec<KeyValueField>,
    pub steps: Vec<GraduationClearanceStep>,
    pub completed_count: usize,
    pub total_count: usize,
}

/// One checklist item from `ZHJW_DEGREE_APPLICATION_CHECKLIST_PATH` (`XWSB`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DegreeApplicationChecklistItem {
    pub item_name: String,
    pub status: String,
    pub completed: bool,
    pub detail: Option<String>,
}

/// Read-only degree application checklist parsed from `ZHJW_DEGREE_APPLICATION_CHECKLIST_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DegreeApplicationChecklist {
    pub student_info: Vec<KeyValueField>,
    pub items: Vec<DegreeApplicationChecklistItem>,
    pub completed_count: usize,
    pub total_count: usize,
}

// ----------------------------------------------------------------------------
// Authenticated Read-Only Fetchers
// ----------------------------------------------------------------------------

/// Fetches all completed courses & grades from
/// `zhjw.cic.tsinghua.edu.cn/cj.cjCjbAll.do?m=yjs_yxkccj`.
pub async fn fetch_all_completed_grades(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<CompletedGradesReport, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_ALL_COMPLETED_GRADES_PATH).await?;
    parse_all_completed_grades_html(&html)
}

/// Fetches key-value student status metadata from
/// `zhjw.cic.tsinghua.edu.cn/jxmh.do?m=yjs_ShowYjsXx`.
pub async fn fetch_student_status_info(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<StudentStatusInfo, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_STUDENT_STATUS_INFO_PATH).await?;
    parse_student_status_info_html(&html)
}

/// Fetches the student's raw ID photo bytes and content-type from
/// `zhjw.cic.tsinghua.edu.cn/xsYjs.xsYjsXjb.do?m=down`.
pub async fn fetch_student_photo_bytes(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<StudentPhotoBytes, InfoExtrasError> {
    let normalized = normalize_legacy_base_url(base_url)?;
    let target = normalized
        .join(ZHJW_STUDENT_PHOTO_PATH.trim_start_matches('/'))
        .map_err(|_| InfoExtrasError::InvalidBaseUrl)?;

    let response = transport
        .send(
            transport
                .client()
                .get(target)
                .header(ACCEPT, "image/*,*/*;q=0.8"),
        )
        .await
        .map_err(|err| InfoExtrasError::Transport(err.to_string()))?;

    let status = response.status();
    let final_url = response.url().clone();
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    check_legacy_response_auth(&normalized, status, &final_url, location.as_deref())?;
    if status == StatusCode::NOT_FOUND {
        return Ok(StudentPhotoBytes {
            bytes: Vec::new(),
            content_type: String::new(),
        });
    }
    if !status.is_success() {
        return Err(InfoExtrasError::HttpStatus(status.as_u16()));
    }

    let bytes = crate::telemetry::timing::read_bounded_bytes(response, MAX_STUDENT_PHOTO_BYTES)
        .await
        .map_err(|err| {
            let msg = format!("{err:?}");
            if msg.contains("TooLarge") || msg.contains("limit") {
                InfoExtrasError::ResponseTooLarge
            } else {
                InfoExtrasError::Transport(msg)
            }
        })?;

    match validate_student_photo_bytes(&bytes, content_type.as_deref()) {
        Ok(photo) => Ok(photo),
        Err(InfoExtrasError::UnexpectedStructure(ref msg))
            if msg.to_ascii_lowercase().contains("not found") =>
        {
            Ok(StudentPhotoBytes {
                bytes: Vec::new(),
                content_type: String::new(),
            })
        }
        Err(err) => Err(err),
    }
}

/// Fetches teacher open communication / office hour records from
/// `zhjw.cic.tsinghua.edu.cn/jxmhkfjl.jxmh_kfjlsjxs.do`.
pub async fn fetch_open_office_hours(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<OpenOfficeHoursPage, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_OPEN_OFFICE_HOURS_PATH).await?;
    parse_open_office_hours_html(&html)
}

/// Fetches CET-4/6 exam admission ticket information from
/// `zhjw.cic.tsinghua.edu.cn/jxmhslj.v_xs_zpb.do?cm=getXsSljInfo`.
pub async fn fetch_cet_ticket_info(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<CetTicketInfo, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_CET_TICKET_INFO_PATH).await?;
    parse_cet_ticket_info_html(&html)
}

/// Fetches the department/major curriculum & training plan from
/// `zhjw.cic.tsinghua.edu.cn/jhYjss.vjhYjssPyfabBs.do?m=yjsGrszzyPyfa`.
pub async fn fetch_major_training_plan(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<MajorTrainingPlan, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_MAJOR_TRAINING_PLAN_PATH).await?;
    parse_major_training_plan_html(&html)
}

/// Fetches master's thesis peer-review scores/status from
/// `zhjw.cic.tsinghua.edu.cn/portal3rd.do?m=sss_lwxwps`.
pub async fn fetch_thesis_review_status(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<ThesisReviewStatus, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_THESIS_REVIEW_STATUS_PATH).await?;
    parse_thesis_review_status_html(&html)
}

/// Fetches master's thesis defense status/info from
/// `zhjw.cic.tsinghua.edu.cn/db.v_db_sslwxxb.do?m=ssIndex&flag=1`.
pub async fn fetch_thesis_defense_info(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<ThesisDefenseInfo, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_THESIS_DEFENSE_INFO_PATH).await?;
    parse_thesis_defense_info_html(&html)
}

/// Fetches graduation pre-application verification status from
/// `zhjw.cic.tsinghua.edu.cn/yjsbyysq.v_yjsbyysq_xxhdb.do?cm=queryGjxx`.
pub async fn fetch_graduation_pre_apply_status(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<GraduationPreApplyStatus, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_GRADUATION_PRE_APPLY_PATH).await?;
    parse_graduation_pre_apply_status_html(&html)
}

/// Fetches graduation clearance steps & status from
/// `bylx.cic.tsinghua.edu.cn/lx_menu_portal3rd.jsp`.
pub async fn fetch_graduation_clearance_status(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<GraduationClearanceStatus, InfoExtrasError> {
    match fetch_legacy_html(transport, base_url, BYLX_GRADUATION_CLEARANCE_PATH).await {
        Ok(html) => parse_graduation_clearance_status_html(&html),
        Err(InfoExtrasError::HttpStatus(500 | 404)) => Ok(GraduationClearanceStatus {
            student_info: Vec::new(),
            steps: Vec::new(),
            completed_count: 0,
            total_count: 0,
        }),
        Err(err) => Err(err),
    }
}

/// Fetches the read-only degree application checklist (`XWSB`) from
/// `zhjw.cic.tsinghua.edu.cn/cicmain.do?url=/cicmain.do&m=page&version=3rd&usesecureprotocol=true`.
pub async fn fetch_degree_application_checklist(
    transport: &CampusHttpTransport,
    base_url: &Url,
) -> Result<DegreeApplicationChecklist, InfoExtrasError> {
    let html = fetch_legacy_html(transport, base_url, ZHJW_DEGREE_APPLICATION_CHECKLIST_PATH).await?;
    parse_degree_application_checklist_html(&html)
}

/// Parses read-only degree application checklist HTML (`ZHJW_DEGREE_APPLICATION_CHECKLIST_PATH`).
pub fn parse_degree_application_checklist_html(
    html: &str,
) -> Result<DegreeApplicationChecklist, InfoExtrasError> {
    ensure_valid_legacy_html(html, "degree application checklist")?;
    let document = Html::parse_document(html);
    let student_info = extract_key_value_fields(&document);

    let mut items = Vec::new();
    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.len() < 2 {
            continue;
        }
        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_item = None;
            let mut col_status = None;
            let mut col_detail = None;
            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_item.is_none()
                    && (norm.contains("项目")
                        || norm.contains("事项")
                        || norm.contains("环节")
                        || norm.contains("步骤")
                        || norm.contains("条件")
                        || norm.contains("名称"))
                {
                    col_item = Some(c);
                } else if col_status.is_none()
                    && (norm.contains("状态")
                        || norm.contains("结果")
                        || norm.contains("审核")
                        || norm.contains("完成"))
                {
                    col_status = Some(c);
                } else if col_detail.is_none()
                    && (norm.contains("说明") || norm.contains("备注") || norm.contains("详情"))
                {
                    col_detail = Some(c);
                }
            }
            if let (Some(ci), Some(cs)) = (col_item, col_status) {
                header_match = Some((idx, ci, cs, col_detail));
                break;
            }
        }
        let Some((header_idx, col_item, col_status, col_detail)) = header_match else {
            continue;
        };
        for row in rows.iter().skip(header_idx + 1) {
            let item_name = row.get(col_item).map(|s| s.trim()).unwrap_or("");
            let status = row.get(col_status).map(|s| s.trim()).unwrap_or("");
            if item_name.is_empty() && status.is_empty() {
                continue;
            }
            let detail = col_detail
                .and_then(|c| row.get(c))
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let completed = status.contains("已完成")
                || status.contains("已通过")
                || status.contains("通过")
                || status.contains("符合")
                || status.contains("已提交")
                || status.contains("已办理")
                || status.eq_ignore_ascii_case("ok")
                || status.eq_ignore_ascii_case("pass")
                || status.eq_ignore_ascii_case("done");
            items.push(DegreeApplicationChecklistItem {
                item_name: item_name.to_owned(),
                status: status.to_owned(),
                completed,
                detail,
            });
        }
    }

    let completed_count = items.iter().filter(|i| i.completed).count();
    let total_count = items.len();
    Ok(DegreeApplicationChecklist {
        student_info,
        items,
        completed_count,
        total_count,
    })
}

// ----------------------------------------------------------------------------
// Resilient Parsers
// ----------------------------------------------------------------------------

/// Validates raw student ID photo bytes and resolves MIME content-type.
pub fn validate_student_photo_bytes(
    bytes: &[u8],
    content_type_header: Option<&str>,
) -> Result<StudentPhotoBytes, InfoExtrasError> {
    if bytes.is_empty() {
        return Err(InfoExtrasError::EmptyBody);
    }
    if bytes.len() > MAX_STUDENT_PHOTO_BYTES {
        return Err(InfoExtrasError::ResponseTooLarge);
    }

    let sniff_bytes = &bytes[..bytes.len().min(4096)];
    let full_lossy = String::from_utf8_lossy(sniff_bytes);
    let full_lower = full_lossy.to_ascii_lowercase();
    let trimmed_prefix = full_lower.trim_start();

    // Detect genuine login/session-expired HTML (UTF-8 or GBK) first.
    // GBK bytes: "请重新登录" = [0xC7, 0xEB, 0xD6, 0xD8, 0xD0, 0xC2, 0xB5, 0xC7, 0xC2, 0xBC],
    //            "用户登录" = [0xD3, 0xC3, 0xBB, 0xA7, 0xB5, 0xC7, 0xC2, 0xBC],
    //            "登陆超时" = [0xB5, 0xC7, 0xC2, 0xBD, 0xB3, 0xAC, 0xCA, 0xB1].
    let has_gbk_login = sniff_bytes
        .windows(10)
        .any(|w| w == [0xC7, 0xEB, 0xD6, 0xD8, 0xD0, 0xC2, 0xB5, 0xC7, 0xC2, 0xBC])
        || sniff_bytes
            .windows(8)
            .any(|w| w == [0xD3, 0xC3, 0xBB, 0xA7, 0xB5, 0xC7, 0xC2, 0xBC])
        || sniff_bytes
            .windows(8)
            .any(|w| w == [0xB5, 0xC7, 0xC2, 0xBD, 0xB3, 0xAC, 0xCA, 0xB1]);
    if has_gbk_login
        || looks_like_login_html(&full_lossy)
        || full_lower.contains("j_acegi_login")
        || full_lower.contains("xklogin")
        || matches!(
            campus_html::classify_page(&full_lossy),
            PageClass::Login | PageClass::Expired
        )
    {
        return Err(InfoExtrasError::SessionExpired);
    }

    // Check for GBK/UTF-8 "no graduation photo record" response from zhjw.
    // GBK bytes: "未找到" = [0xCE, 0xB4, 0xD5, 0xD2, 0xB5, 0xBD],
    //            "无照片" = [0xCE, 0xDE, 0xD5, 0xD5, 0xC6, 0xAC],
    //            "没有照片" = [0xC3, 0xBB, 0xD3, 0xD0, 0xD5, 0xD5, 0xC6, 0xAC],
    //            "暂无照片" = [0xD4, 0xDD, 0xCE, 0xDE, 0xD5, 0xD5, 0xC6, 0xAC],
    //            "照片" = [0xD5, 0xD5, 0xC6, 0xAC].
    let has_gbk_no_photo = sniff_bytes
        .windows(6)
        .any(|w| w == [0xCE, 0xB4, 0xD5, 0xD2, 0xB5, 0xBD])
        || sniff_bytes
            .windows(6)
            .any(|w| w == [0xCE, 0xDE, 0xD5, 0xD5, 0xC6, 0xAC])
        || sniff_bytes
            .windows(8)
            .any(|w| w == [0xC3, 0xBB, 0xD3, 0xD0, 0xD5, 0xD5, 0xC6, 0xAC])
        || sniff_bytes
            .windows(8)
            .any(|w| w == [0xD4, 0xDD, 0xCE, 0xDE, 0xD5, 0xD5, 0xC6, 0xAC]);
    if has_gbk_no_photo
        || full_lossy.contains("未找到")
        || full_lossy.contains("没有找到")
        || full_lossy.contains("无照片")
        || full_lossy.contains("没有照片")
        || full_lossy.contains("暂无照片")
        || full_lossy.contains("无记录")
        || full_lossy.contains("未上传")
        || full_lower.contains("not found")
        || full_lower.contains("no photo")
    {
        return Err(InfoExtrasError::UnexpectedStructure(
            "student graduation photo record not found".to_owned(),
        ));
    }

    let header_mime = content_type_header
        .map(|ct| ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
        .filter(|ct| !ct.is_empty());

    let looks_like_html_doc = trimmed_prefix.starts_with("<!doctype")
        || trimmed_prefix.starts_with("<html")
        || trimmed_prefix.starts_with("<script")
        || trimmed_prefix.starts_with("<head")
        || trimmed_prefix.starts_with("<body")
        || trimmed_prefix.starts_with("<meta")
        || trimmed_prefix.starts_with("<!--");
    if looks_like_html_doc
        || header_mime
            .as_deref()
            .is_some_and(|ct| ct.starts_with("text/html") || ct.starts_with("application/xhtml"))
    {
        return Err(InfoExtrasError::UnexpectedStructure(
            "student graduation photo record not found (HTML response)".to_owned(),
        ));
    }

    let detected_mime = detect_image_mime(bytes);
    let content_type = match (header_mime, detected_mime) {
        (Some(ct), _) if ct.starts_with("image/") => ct,
        (_, Some(detected)) => detected.to_owned(),
        (Some(ct), None) if ct == "application/octet-stream" => {
            return Err(InfoExtrasError::UnexpectedStructure(
                "octet-stream payload does not match a recognized image format".to_owned(),
            ));
        }
        _ => {
            return Err(InfoExtrasError::UnexpectedStructure(
                "response bytes are not a recognized image format".to_owned(),
            ));
        }
    };

    Ok(StudentPhotoBytes {
        bytes: bytes.to_vec(),
        content_type,
    })
}

/// Parses all completed graduate courses & grades HTML (`ZHJW_ALL_COMPLETED_GRADES_PATH`).
pub fn parse_all_completed_grades_html(
    html: &str,
) -> Result<CompletedGradesReport, InfoExtrasError> {
    ensure_valid_legacy_html(html, "all completed grades")?;
    let document = Html::parse_document(html);

    let mut courses = Vec::new();
    let mut summary_fields = Vec::new();
    let mut found_table = false;

    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.len() < 2 {
            continue;
        }

        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_sem = None;
            let mut col_code = None;
            let mut col_seq = None;
            let mut col_name = None;
            let mut col_credit = None;
            let mut col_grade = None;
            let mut col_gp = None;
            let mut col_prop = None;
            let mut col_exam = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_sem.is_none()
                    && (norm.contains("学年学期")
                        || norm.contains("学期")
                        || norm.contains("semester")
                        || norm.contains("term"))
                {
                    col_sem = Some(c);
                } else if col_code.is_none()
                    && (norm.contains("课程号")
                        || norm.contains("课程代码")
                        || norm.contains("course no")
                        || norm.contains("course code"))
                {
                    col_code = Some(c);
                } else if col_seq.is_none()
                    && (norm.contains("课序号") || norm.contains("sequence"))
                {
                    col_seq = Some(c);
                } else if col_name.is_none()
                    && (norm.contains("课程名")
                        || norm.contains("课程名称")
                        || norm.contains("course name")
                        || norm.contains("course title"))
                {
                    col_name = Some(c);
                } else if col_credit.is_none()
                    && (norm == "学分" || norm.contains("学分") || norm.contains("credit"))
                {
                    col_credit = Some(c);
                } else if col_gp.is_none()
                    && (norm.contains("绩点") || norm.contains("grade point") || norm == "gpa")
                {
                    col_gp = Some(c);
                } else if col_grade.is_none()
                    && (norm == "成绩"
                        || norm.contains("成绩")
                        || norm == "grade"
                        || norm == "score")
                {
                    col_grade = Some(c);
                } else if col_prop.is_none()
                    && (norm.contains("课程属性")
                        || norm.contains("课程类别")
                        || norm.contains("学位课")
                        || norm.contains("性质"))
                {
                    col_prop = Some(c);
                } else if col_exam.is_none()
                    && (norm.contains("考核方式")
                        || norm.contains("修读方式")
                        || norm.contains("备注"))
                {
                    col_exam = Some(c);
                }
            }

            if let (Some(cn), Some(cc), Some(cg)) = (col_name, col_credit, col_grade) {
                header_match = Some((
                    idx, col_sem, col_code, col_seq, cn, cc, cg, col_gp, col_prop, col_exam,
                ));
                break;
            }
        }

        let Some((
            header_idx,
            col_sem,
            col_code,
            col_seq,
            col_name,
            col_credit,
            col_grade,
            col_gp,
            col_prop,
            col_exam,
        )) = header_match
        else {
            continue;
        };

        found_table = true;
        for row in rows.iter().skip(header_idx + 1) {
            if is_empty_state_row(row) {
                continue;
            }
            let joined = row.join(" ");
            if looks_like_summary_row(&joined) {
                collect_summary_pairs_from_row(row, &mut summary_fields);
                continue;
            }
            let min_cols = col_name.max(col_credit).max(col_grade) + 1;
            if row.len() < min_cols {
                continue;
            }
            let course_name = row[col_name].trim();
            let grade = row[col_grade].trim();
            let credit_str = row[col_credit].trim();
            if course_name.is_empty() || grade.is_empty() {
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
                .and_then(|s| parse_optional_f64(s));

            courses.push(CompletedCourseGrade {
                semester: get_cell_or_empty(row, col_sem),
                course_code: get_cell_or_empty(row, col_code),
                course_sequence: get_nonempty_cell(row, col_seq),
                course_name: course_name.to_owned(),
                credit,
                grade: grade.to_owned(),
                grade_point,
                course_property: get_nonempty_cell(row, col_prop),
                exam_type: get_nonempty_cell(row, col_exam),
            });
        }
    }

    if !found_table {
        return Err(InfoExtrasError::InvalidHtml(
            "all completed grades HTML did not contain a recognizable grade table".to_owned(),
        ));
    }

    Ok(CompletedGradesReport {
        courses,
        summary_fields,
    })
}

/// Parses student status key-value metadata HTML (`ZHJW_STUDENT_STATUS_INFO_PATH`).
pub fn parse_student_status_info_html(html: &str) -> Result<StudentStatusInfo, InfoExtrasError> {
    ensure_valid_legacy_html(html, "student status info")?;
    let document = Html::parse_document(html);
    let fields = extract_key_value_fields(&document);

    if fields.is_empty() {
        return Err(InfoExtrasError::InvalidHtml(
            "student status HTML did not contain recognizable key-value metadata".to_owned(),
        ));
    }

    Ok(StudentStatusInfo {
        student_id: find_field_value(&fields, &["学号", "student id"]),
        name: find_field_value(&fields, &["姓名", "name"]),
        gender: find_field_value(&fields, &["性别", "gender"]),
        department: find_field_value(&fields, &["院系", "所在院系", "学院", "department"]),
        major: find_field_value(&fields, &["专业", "学科专业", "一级学科", "major"]),
        degree_type: find_field_value(
            &fields,
            &["培养层次", "学位类别", "学生类别", "攻读学位", "degree"],
        ),
        advisor: find_field_value(&fields, &["导师", "指导教师", "advisor"]),
        enrollment_date: find_field_value(&fields, &["入学年月", "入学日期", "入学时间"]),
        expected_graduation: find_field_value(
            &fields,
            &["预计毕业年月", "预计毕业时间", "毕业年月"],
        ),
        status: find_field_value(&fields, &["学籍状态", "在校状态", "当前状态", "status"]),
        fields,
    })
}

/// Parses teacher open communication / office hour records HTML (`ZHJW_OPEN_OFFICE_HOURS_PATH`).
pub fn parse_open_office_hours_html(html: &str) -> Result<OpenOfficeHoursPage, InfoExtrasError> {
    ensure_valid_legacy_html(html, "open office hours")?;
    let document = Html::parse_document(html);

    let mut records = Vec::new();
    let mut found_table = false;

    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.is_empty() {
            continue;
        }

        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_sem = None;
            let mut col_teacher = None;
            let mut col_dept = None;
            let mut col_time = None;
            let mut col_loc = None;
            let mut col_topic = None;
            let mut col_contact = None;
            let mut col_status = None;
            let mut col_remarks = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_sem.is_none() && (norm.contains("学期") || norm.contains("semester")) {
                    col_sem = Some(c);
                } else if col_teacher.is_none()
                    && (norm.contains("教师")
                        || norm.contains("老师")
                        || norm.contains("姓名")
                        || norm.contains("teacher"))
                {
                    col_teacher = Some(c);
                } else if col_dept.is_none()
                    && (norm.contains("院系") || norm.contains("单位") || norm.contains("学院"))
                {
                    col_dept = Some(c);
                } else if col_time.is_none()
                    && (norm.contains("开放时间")
                        || norm.contains("交流时间")
                        || norm.contains("时间")
                        || norm.contains("time"))
                {
                    col_time = Some(c);
                } else if col_loc.is_none()
                    && (norm.contains("地点") || norm.contains("办公室") || norm.contains("location"))
                {
                    col_loc = Some(c);
                } else if col_topic.is_none()
                    && (norm.contains("主题")
                        || norm.contains("内容")
                        || norm.contains("方式")
                        || norm.contains("topic"))
                {
                    col_topic = Some(c);
                } else if col_contact.is_none()
                    && (norm.contains("联系") || norm.contains("邮箱") || norm.contains("电话"))
                {
                    col_contact = Some(c);
                } else if col_status.is_none()
                    && (norm.contains("状态") || norm.contains("status"))
                {
                    col_status = Some(c);
                } else if col_remarks.is_none() && norm.contains("备注") {
                    col_remarks = Some(c);
                }
            }

            if let (Some(ct), Some(ctime)) = (col_teacher, col_time) {
                header_match = Some((
                    idx, col_sem, ct, col_dept, ctime, col_loc, col_topic, col_contact, col_status,
                    col_remarks,
                ));
                break;
            }
        }

        let Some((
            header_idx,
            col_sem,
            col_teacher,
            col_dept,
            col_time,
            col_loc,
            col_topic,
            col_contact,
            col_status,
            col_remarks,
        )) = header_match
        else {
            continue;
        };

        found_table = true;
        for row in rows.iter().skip(header_idx + 1) {
            if is_empty_state_row(row) {
                continue;
            }
            let min_cols = col_teacher.max(col_time) + 1;
            if row.len() < min_cols {
                continue;
            }
            let teacher_name = row[col_teacher].trim();
            let office_time = row[col_time].trim();
            if teacher_name.is_empty() && office_time.is_empty() {
                continue;
            }
            records.push(OpenOfficeHourRecord {
                semester: get_nonempty_cell(row, col_sem),
                teacher_name: teacher_name.to_owned(),
                department: get_nonempty_cell(row, col_dept),
                office_time: office_time.to_owned(),
                location: get_nonempty_cell(row, col_loc),
                topic: get_nonempty_cell(row, col_topic),
                contact: get_nonempty_cell(row, col_contact),
                status: get_nonempty_cell(row, col_status),
                remarks: get_nonempty_cell(row, col_remarks),
            });
        }
    }

    if !found_table {
        let body_text = normalize_whitespace(&document.root_element().text().collect::<Vec<_>>().join(" "));
        if is_empty_state_label(&body_text) {
            return Ok(OpenOfficeHoursPage { records });
        }
        return Err(InfoExtrasError::InvalidHtml(
            "open office hours HTML did not contain a recognizable table".to_owned(),
        ));
    }

    Ok(OpenOfficeHoursPage { records })
}

/// Parses CET-4/6 admission ticket info from HTML (or JSON fallback) returned by
/// `ZHJW_CET_TICKET_INFO_PATH`.
pub fn parse_cet_ticket_info_html(body: &str) -> Result<CetTicketInfo, InfoExtrasError> {
    if body.trim().is_empty() {
        return Err(InfoExtrasError::EmptyBody);
    }

    // Some deployments return JSON directly from `cm=getXsSljInfo`.
    let trimmed = body.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return parse_cet_ticket_info_json(trimmed);
    }

    ensure_valid_legacy_html(body, "CET ticket info")?;
    let document = Html::parse_document(body);

    let mut tickets = Vec::new();
    let mut found_table = false;

    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.len() < 2 {
            continue;
        }
        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_session = None;
            let mut col_level = None;
            let mut col_ticket = None;
            let mut col_date = None;
            let mut col_room = None;
            let mut col_seat = None;
            let mut col_campus = None;
            let mut col_status = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_session.is_none()
                    && (norm.contains("考次") || norm.contains("学年学期") || norm.contains("学期"))
                {
                    col_session = Some(c);
                } else if col_level.is_none()
                    && (norm.contains("级别")
                        || norm.contains("语种")
                        || norm.contains("科目")
                        || norm.contains("level"))
                {
                    col_level = Some(c);
                } else if col_ticket.is_none()
                    && (norm.contains("准考证") || norm.contains("ticket"))
                {
                    col_ticket = Some(c);
                } else if col_date.is_none()
                    && (norm.contains("考试时间") || norm.contains("考试日期") || norm.contains("时间"))
                {
                    col_date = Some(c);
                } else if col_room.is_none()
                    && (norm.contains("考场") || norm.contains("地点") || norm.contains("room"))
                {
                    col_room = Some(c);
                } else if col_seat.is_none()
                    && (norm.contains("座位") || norm.contains("seat"))
                {
                    col_seat = Some(c);
                } else if col_campus.is_none() && norm.contains("校区") {
                    col_campus = Some(c);
                } else if col_status.is_none() && norm.contains("状态") {
                    col_status = Some(c);
                }
            }

            if col_level.is_some() || col_ticket.is_some() {
                header_match = Some((
                    idx,
                    col_session,
                    col_level,
                    col_ticket,
                    col_date,
                    col_room,
                    col_seat,
                    col_campus,
                    col_status,
                ));
                break;
            }
        }

        let Some((
            header_idx,
            col_session,
            col_level,
            col_ticket,
            col_date,
            col_room,
            col_seat,
            col_campus,
            col_status,
        )) = header_match
        else {
            continue;
        };

        found_table = true;
        for row in rows.iter().skip(header_idx + 1) {
            if is_empty_state_row(row) {
                continue;
            }
            let level = get_nonempty_cell(row, col_level);
            let ticket_no = get_nonempty_cell(row, col_ticket);
            if level.is_none() && ticket_no.is_none() {
                continue;
            }
            tickets.push(CetTicketRecord {
                exam_session: get_nonempty_cell(row, col_session),
                exam_level: level.unwrap_or_default(),
                ticket_number: ticket_no,
                exam_date: get_nonempty_cell(row, col_date),
                exam_room: get_nonempty_cell(row, col_room),
                seat_number: get_nonempty_cell(row, col_seat),
                campus: get_nonempty_cell(row, col_campus),
                status: get_nonempty_cell(row, col_status),
                extra_fields: Vec::new(),
            });
        }
    }

    let fields = extract_key_value_fields(&document);
    if tickets.is_empty() && !fields.is_empty() {
        let ticket_no = find_field_value(&fields, &["准考证号", "准考证"]);
        let level = find_field_value(&fields, &["考试级别", "语种级别", "报考语种", "考试科目"]);
        if ticket_no.is_some() || level.is_some() {
            tickets.push(CetTicketRecord {
                exam_session: find_field_value(&fields, &["考次", "考试学期", "学期"]),
                exam_level: level.unwrap_or_default(),
                ticket_number: ticket_no,
                exam_date: find_field_value(&fields, &["考试时间", "考试日期"]),
                exam_room: find_field_value(&fields, &["考场", "考场号", "考试地点"]),
                seat_number: find_field_value(&fields, &["座位号", "座位"]),
                campus: find_field_value(&fields, &["校区"]),
                status: find_field_value(&fields, &["报名状态", "状态"]),
                extra_fields: Vec::new(),
            });
        }
    }

    let body_text = normalize_whitespace(&document.root_element().text().collect::<Vec<_>>().join(" "));
    let notice = if tickets.is_empty() && is_empty_state_label(&body_text) {
        Some(body_text)
    } else {
        None
    };

    if !found_table && tickets.is_empty() && fields.is_empty() && notice.is_none() {
        return Err(InfoExtrasError::InvalidHtml(
            "CET ticket info HTML did not contain recognizable ticket data".to_owned(),
        ));
    }

    Ok(CetTicketInfo {
        tickets,
        fields,
        notice,
    })
}

fn parse_cet_ticket_info_json(body: &str) -> Result<CetTicketInfo, InfoExtrasError> {
    let root = parse_json_body(body)?;
    if let Some(obj) = root.as_object() {
        check_api_result(obj)?;
    }

    let mut tickets = Vec::new();
    let mut fields = Vec::new();
    let mut notice = None;

    let items: Vec<&Value> = match &root {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(obj) => {
            if let Some(arr) = ["rows", "list", "data", "resultList"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_array))
            {
                arr.iter().collect()
            } else if let Some(inner) = obj.get("data").and_then(Value::as_object) {
                vec![obj.get("data").expect("checked")]
                    .into_iter()
                    .filter(|_| !inner.is_empty())
                    .collect()
            } else {
                if let Some(msg) = obj
                    .get("msg")
                    .or_else(|| obj.get("message"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    notice = Some(msg.to_owned());
                }
                vec![&root]
            }
        }
        _ => {
            return Err(InfoExtrasError::UnexpectedStructure(
                "CET ticket JSON root must be an object or array".to_owned(),
            ));
        }
    };

    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let non_empty = |s: String| (!s.is_empty()).then_some(s);
        let level = non_empty(optional_str(obj, &["ksjb", "yzjb", "kskm", "examLevel", "level"]));
        let ticket_number = non_empty(optional_str(obj, &["zkzh", "ticketNumber", "ticketNo"]));
        let exam_room = non_empty(optional_str(obj, &["kch", "kcdz", "kc", "examRoom", "room"]));
        let seat_number = non_empty(optional_str(obj, &["zwh", "seatNumber", "seat"]));
        let exam_date = non_empty(optional_str(obj, &["kssj", "ksrq", "examDate", "examTime"]));
        let exam_session = non_empty(optional_str(obj, &["ksmc", "xnxq", "session"]));
        let campus = non_empty(optional_str(obj, &["xq", "xqmc", "campus"]));
        let status = non_empty(optional_str(obj, &["zt", "bmzt", "status"]));

        if level.is_some() || ticket_number.is_some() || exam_room.is_some() {
            tickets.push(CetTicketRecord {
                exam_session,
                exam_level: level.unwrap_or_default(),
                ticket_number,
                exam_date,
                exam_room,
                seat_number,
                campus,
                status,
                extra_fields: Vec::new(),
            });
        }
        for (k, v) in obj {
            if let Some(s) = value_as_clean_string(v) {
                fields.push(KeyValueField {
                    label: k.clone(),
                    value: s,
                });
            }
        }
    }

    Ok(CetTicketInfo {
        tickets,
        fields,
        notice,
    })
}

/// Parses department/major curriculum & training plan HTML (`ZHJW_MAJOR_TRAINING_PLAN_PATH`).
pub fn parse_major_training_plan_html(html: &str) -> Result<MajorTrainingPlan, InfoExtrasError> {
    ensure_valid_legacy_html(html, "major training plan")?;
    let document = Html::parse_document(html);

    let title_sel = Selector::parse("h1, h2, h3, .title, caption").expect("static selector");
    let title = document
        .select(&title_sel)
        .map(extract_readonly_text)
        .find(|t| !t.is_empty() && !is_empty_state_label(t));

    let metadata = extract_key_value_fields(&document);
    let mut sections = Vec::new();
    let mut saw_table = false;

    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.is_empty() {
            continue;
        }
        saw_table = true;

        let section_title = find_table_title(table, &rows)
            .unwrap_or_else(|| format!("Section {}", sections.len() + 1));

        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_code = None;
            let mut col_name = None;
            let mut col_credit = None;
            let mut col_hours = None;
            let mut col_sem = None;
            let mut col_cat = None;
            let mut col_req = None;
            let mut col_remarks = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_code.is_none()
                    && (norm.contains("课程号")
                        || norm.contains("课程代码")
                        || norm.contains("course no")
                        || norm.contains("course code"))
                {
                    col_code = Some(c);
                } else if col_name.is_none()
                    && (norm.contains("课程名")
                        || norm.contains("课程名称")
                        || norm.contains("course name"))
                {
                    col_name = Some(c);
                } else if col_credit.is_none()
                    && (norm == "学分" || norm.contains("学分") || norm.contains("credit"))
                {
                    col_credit = Some(c);
                } else if col_hours.is_none()
                    && (norm.contains("学时") || norm.contains("hours"))
                {
                    col_hours = Some(c);
                } else if col_sem.is_none()
                    && (norm.contains("开课学期")
                        || norm.contains("建议学期")
                        || norm.contains("学期")
                        || norm.contains("semester"))
                {
                    col_sem = Some(c);
                } else if col_cat.is_none()
                    && (norm.contains("课程类别")
                        || norm.contains("课程属性")
                        || norm.contains("环节")
                        || norm.contains("category"))
                {
                    col_cat = Some(c);
                } else if col_req.is_none()
                    && (norm.contains("必修") || norm.contains("选修") || norm.contains("是否学位课"))
                {
                    col_req = Some(c);
                } else if col_remarks.is_none() && norm.contains("备注") {
                    col_remarks = Some(c);
                }
            }

            if let (Some(cc), Some(cn)) = (col_code, col_name) {
                header_match = Some((
                    idx, cc, cn, col_credit, col_hours, col_sem, col_cat, col_req, col_remarks,
                ));
                break;
            }
        }

        if let Some((
            header_idx,
            col_code,
            col_name,
            col_credit,
            col_hours,
            col_sem,
            col_cat,
            col_req,
            col_remarks,
        )) = header_match
        {
            let mut courses = Vec::new();
            for row in rows.iter().skip(header_idx + 1) {
                if is_empty_state_row(row) {
                    continue;
                }
                let min_cols = col_code.max(col_name) + 1;
                if row.len() < min_cols {
                    continue;
                }
                let code = row[col_code].trim();
                let name = row[col_name].trim();
                if code.is_empty() && name.is_empty() {
                    continue;
                }
                if looks_like_summary_row(name) || looks_like_summary_row(code) {
                    continue;
                }
                let cat = get_nonempty_cell(row, col_cat);
                let req_text = get_nonempty_cell(row, col_req);
                let required = req_text
                    .as_deref()
                    .or(cat.as_deref())
                    .and_then(parse_required_flag);

                courses.push(TrainingPlanCourse {
                    course_code: code.to_owned(),
                    course_name: name.to_owned(),
                    credit: col_credit
                        .and_then(|c| row.get(c))
                        .and_then(|s| parse_optional_f64(s)),
                    hours: get_nonempty_cell(row, col_hours),
                    semester: get_nonempty_cell(row, col_sem),
                    course_category: cat,
                    required,
                    remarks: get_nonempty_cell(row, col_remarks),
                });
            }
            sections.push(TrainingPlanSection {
                title: section_title,
                courses,
                raw_rows: Vec::new(),
            });
        } else {
            sections.push(TrainingPlanSection {
                title: section_title,
                courses: Vec::new(),
                raw_rows: rows,
            });
        }
    }

    if !saw_table && metadata.is_empty() {
        return Err(InfoExtrasError::InvalidHtml(
            "major training plan HTML did not contain recognizable tables".to_owned(),
        ));
    }

    Ok(MajorTrainingPlan {
        title,
        metadata,
        sections,
    })
}

/// Parses master's thesis peer-review scores/status HTML (`ZHJW_THESIS_REVIEW_STATUS_PATH`).
pub fn parse_thesis_review_status_html(html: &str) -> Result<ThesisReviewStatus, InfoExtrasError> {
    ensure_valid_legacy_html(html, "thesis review status")?;
    let document = Html::parse_document(html);
    let metadata = extract_key_value_fields(&document);

    let mut reviews = Vec::new();
    let mut found_table = false;

    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.len() < 2 {
            continue;
        }
        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_reviewer = None;
            let mut col_type = None;
            let mut col_sent = None;
            let mut col_return = None;
            let mut col_score = None;
            let mut col_conclusion = None;
            let mut col_status = None;
            let mut col_comments = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_reviewer.is_none()
                    && (norm.contains("评阅人")
                        || norm.contains("专家")
                        || norm.contains("评阅序号")
                        || norm.contains("编号")
                        || norm.contains("reviewer"))
                {
                    col_reviewer = Some(c);
                } else if col_type.is_none()
                    && (norm.contains("评阅方式") || norm.contains("送审方式") || norm.contains("类型"))
                {
                    col_type = Some(c);
                } else if col_sent.is_none()
                    && (norm.contains("送审日期") || norm.contains("送审时间"))
                {
                    col_sent = Some(c);
                } else if col_return.is_none()
                    && (norm.contains("返回日期")
                        || norm.contains("评阅日期")
                        || norm.contains("返回时间"))
                {
                    col_return = Some(c);
                } else if col_score.is_none()
                    && (norm.contains("评阅成绩")
                        || norm.contains("分数")
                        || norm.contains("成绩")
                        || norm.contains("等级")
                        || norm.contains("score"))
                {
                    col_score = Some(c);
                } else if col_conclusion.is_none()
                    && (norm.contains("结论") || norm.contains("同意答辩") || norm.contains("结果"))
                {
                    col_conclusion = Some(c);
                } else if col_status.is_none()
                    && (norm.contains("状态") || norm.contains("status"))
                {
                    col_status = Some(c);
                } else if col_comments.is_none()
                    && (norm.contains("意见") || norm.contains("备注"))
                {
                    col_comments = Some(c);
                }
            }

            if col_reviewer.is_some()
                && (col_score.is_some() || col_conclusion.is_some() || col_status.is_some())
            {
                header_match = Some((
                    idx,
                    col_reviewer.expect("checked"),
                    col_type,
                    col_sent,
                    col_return,
                    col_score,
                    col_conclusion,
                    col_status,
                    col_comments,
                ));
                break;
            }
        }

        let Some((
            header_idx,
            col_reviewer,
            col_type,
            col_sent,
            col_return,
            col_score,
            col_conclusion,
            col_status,
            col_comments,
        )) = header_match
        else {
            continue;
        };

        found_table = true;
        for row in rows.iter().skip(header_idx + 1) {
            if is_empty_state_row(row) {
                continue;
            }
            if row.len() <= col_reviewer {
                continue;
            }
            let reviewer_label = row[col_reviewer].trim();
            if reviewer_label.is_empty() {
                continue;
            }
            reviews.push(ThesisReviewItem {
                reviewer_label: reviewer_label.to_owned(),
                review_type: get_nonempty_cell(row, col_type),
                sent_date: get_nonempty_cell(row, col_sent),
                return_date: get_nonempty_cell(row, col_return),
                score: get_nonempty_cell(row, col_score),
                conclusion: get_nonempty_cell(row, col_conclusion),
                status: get_nonempty_cell(row, col_status),
                comments: get_nonempty_cell(row, col_comments),
            });
        }
    }

    if !found_table && metadata.is_empty() {
        // Authenticated zhjw portal3rd.do?m=sss_lwxwps renders a tab menu (e.g. "毕业预申请")
        // when the student has not yet entered master's thesis peer review.
        let is_portal_empty_state = html.contains("tab_menu")
            || html.contains("毕业预申请")
            || html.contains("暂无")
            || html.contains("没有");
        if !is_portal_empty_state {
            return Err(InfoExtrasError::InvalidHtml(
                "thesis review status HTML did not contain recognizable tables or metadata".to_owned(),
            ));
        }
    }

    Ok(ThesisReviewStatus {
        thesis_title: find_field_value(&metadata, &["论文题目", "中文题目", "题目"]),
        overall_status: find_field_value(&metadata, &["评阅状态", "审核状态", "总体状态", "状态"]),
        metadata,
        reviews,
    })
}

/// Parses master's thesis defense status/info HTML (`ZHJW_THESIS_DEFENSE_INFO_PATH`).
pub fn parse_thesis_defense_info_html(html: &str) -> Result<ThesisDefenseInfo, InfoExtrasError> {
    ensure_valid_legacy_html(html, "thesis defense info")?;
    let document = Html::parse_document(html);
    let metadata = extract_key_value_fields(&document);

    let mut sections = Vec::new();
    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.is_empty() {
            continue;
        }
        let title = find_table_title(table, &rows)
            .unwrap_or_else(|| format!("Section {}", sections.len() + 1));
        sections.push(GraduateProgressSection { title, rows });
    }

    if metadata.is_empty() && sections.is_empty() {
        if !(html.contains("tab_menu") || html.contains("page_gong") || html.contains("alert(") || html.contains("暂无") || html.contains("没有") || html.contains("未开放") || html.contains("不在") || html.contains("无权") || html.contains("不能") || html.contains("非毕业") || html.contains("清华大学")) {
            return Err(InfoExtrasError::InvalidHtml(
            "thesis defense info HTML did not contain recognizable tables or metadata".to_owned(),
        ));
        }
    }

    Ok(ThesisDefenseInfo {
        thesis_title: find_field_value(&metadata, &["论文题目", "中文题目", "论文中文题目"]),
        english_title: find_field_value(&metadata, &["英文题目", "论文英文题目"]),
        defense_status: find_field_value(&metadata, &["答辩状态", "审核状态", "申请状态", "状态"]),
        defense_date: find_field_value(&metadata, &["答辩时间", "答辩日期"]),
        defense_location: find_field_value(&metadata, &["答辩地点", "地点"]),
        committee_chair: find_field_value(&metadata, &["答辩委员会主席", "答辩主席", "主席"]),
        secretary: find_field_value(&metadata, &["答辩秘书", "秘书"]),
        result: find_field_value(&metadata, &["答辩结果", "表决结果", "答辩结论"]),
        metadata,
        sections,
    })
}

/// Parses graduation pre-application verification status HTML (`ZHJW_GRADUATION_PRE_APPLY_PATH`).
pub fn parse_graduation_pre_apply_status_html(
    html: &str,
) -> Result<GraduationPreApplyStatus, InfoExtrasError> {
    ensure_valid_legacy_html(html, "graduation pre-apply status")?;
    let document = Html::parse_document(html);
    let fields = extract_key_value_fields(&document);
    let mut checks = Vec::new();

    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.len() < 2 {
            continue;
        }
        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_item = None;
            let mut col_status = None;
            let mut col_detail = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_item.is_none()
                    && (norm.contains("核对项目")
                        || norm.contains("检查项")
                        || norm.contains("项目")
                        || norm.contains("环节")
                        || norm.contains("item"))
                {
                    col_item = Some(c);
                } else if col_status.is_none()
                    && (norm.contains("状态")
                        || norm.contains("结果")
                        || norm.contains("是否通过")
                        || norm.contains("status"))
                {
                    col_status = Some(c);
                } else if col_detail.is_none()
                    && (norm.contains("说明") || norm.contains("详情") || norm.contains("备注"))
                {
                    col_detail = Some(c);
                }
            }

            if let (Some(ci), Some(cs)) = (col_item, col_status) {
                header_match = Some((idx, ci, cs, col_detail));
                break;
            }
        }

        let Some((header_idx, col_item, col_status, col_detail)) = header_match else {
            continue;
        };

        for row in rows.iter().skip(header_idx + 1) {
            if is_empty_state_row(row) {
                continue;
            }
            let min_cols = col_item.max(col_status) + 1;
            if row.len() < min_cols {
                continue;
            }
            let item = row[col_item].trim();
            let status = row[col_status].trim();
            if item.is_empty() && status.is_empty() {
                continue;
            }
            checks.push(GraduationCheckItem {
                item: item.to_owned(),
                status: status.to_owned(),
                detail: get_nonempty_cell(row, col_detail),
            });
        }
    }

    if fields.is_empty() && checks.is_empty() {
        if !(html.contains("tab_menu") || html.contains("page_gong") || html.contains("alert(") || html.contains("暂无") || html.contains("没有") || html.contains("未开放") || html.contains("不在") || html.contains("无权") || html.contains("不能") || html.contains("非毕业") || html.contains("清华大学")) {
            return Err(InfoExtrasError::InvalidHtml(
            "graduation pre-apply HTML did not contain recognizable status data".to_owned(),
        ));
        }
    }

    let apply_status = find_field_value(
        &fields,
        &["核对状态", "申请状态", "审核状态", "预申请状态", "状态"],
    );
    let verified = find_field_value(&fields, &["是否已核对", "是否确认", "是否通过"])
        .as_deref()
        .or(apply_status.as_deref())
        .and_then(parse_completion_flag);

    Ok(GraduationPreApplyStatus {
        apply_status,
        expected_graduation_date: find_field_value(
            &fields,
            &["预计毕业时间", "预计毕业年月", "毕业年月", "毕业日期"],
        ),
        degree_type: find_field_value(&fields, &["学位类别", "毕业类型", "培养层次"]),
        verified,
        fields,
        checks,
    })
}

/// Parses graduation clearance steps & status HTML (`BYLX_GRADUATION_CLEARANCE_PATH`).
pub fn parse_graduation_clearance_status_html(
    html: &str,
) -> Result<GraduationClearanceStatus, InfoExtrasError> {
    ensure_valid_legacy_html(html, "graduation clearance status")?;
    let document = Html::parse_document(html);
    let student_info = extract_key_value_fields(&document);

    let mut steps = Vec::new();
    let mut found_table = false;

    for table in collect_leaf_tables(&document) {
        let rows = extract_readonly_table_rows(table);
        if rows.len() < 2 {
            continue;
        }
        let mut header_match = None;
        for (idx, row) in rows.iter().enumerate() {
            let mut col_step = None;
            let mut col_dept = None;
            let mut col_status = None;
            let mut col_time = None;
            let mut col_note = None;

            for (c, cell) in row.iter().enumerate() {
                let norm = cell.trim().to_ascii_lowercase();
                if col_step.is_none()
                    && (norm.contains("环节")
                        || norm.contains("离校项目")
                        || norm.contains("办理项目")
                        || norm.contains("项目名称")
                        || norm.contains("事项"))
                {
                    col_step = Some(c);
                } else if col_dept.is_none()
                    && (norm.contains("办理部门")
                        || norm.contains("负责部门")
                        || norm.contains("部门")
                        || norm.contains("单位"))
                {
                    col_dept = Some(c);
                } else if col_status.is_none()
                    && (norm.contains("办理状态")
                        || norm.contains("离校状态")
                        || norm.contains("状态")
                        || norm.contains("结果"))
                {
                    col_status = Some(c);
                } else if col_time.is_none()
                    && (norm.contains("办理时间") || norm.contains("时间"))
                {
                    col_time = Some(c);
                } else if col_note.is_none()
                    && (norm.contains("地点")
                        || norm.contains("说明")
                        || norm.contains("备注")
                        || norm.contains("须知"))
                {
                    col_note = Some(c);
                }
            }

            // Some bylx tables list `办理部门` as the primary step column without a separate `环节` column.
            let primary_step = col_step.or(col_dept);
            if let (Some(cs), Some(cst)) = (primary_step, col_status) {
                let dept_col = if col_step.is_some() { col_dept } else { None };
                header_match = Some((idx, cs, dept_col, cst, col_time, col_note));
                break;
            }
        }

        let Some((header_idx, col_step, col_dept, col_status, col_time, col_note)) = header_match
        else {
            continue;
        };

        found_table = true;
        for row in rows.iter().skip(header_idx + 1) {
            if is_empty_state_row(row) {
                continue;
            }
            let min_cols = col_step.max(col_status) + 1;
            if row.len() < min_cols {
                continue;
            }
            let step_name = row[col_step].trim();
            let status = row[col_status].trim();
            if step_name.is_empty() && status.is_empty() {
                continue;
            }
            let completed = parse_completion_flag(status);
            steps.push(GraduationClearanceStep {
                step_name: step_name.to_owned(),
                department: get_nonempty_cell(row, col_dept),
                status: status.to_owned(),
                completed,
                handled_at: get_nonempty_cell(row, col_time),
                location_or_note: get_nonempty_cell(row, col_note),
            });
        }
    }

    if !found_table {
        if !(html.contains("tab_menu") || html.contains("page_gong") || html.contains("alert(") || html.contains("暂无") || html.contains("没有") || html.contains("未开放") || html.contains("不在") || html.contains("无权") || html.contains("不能") || html.contains("非毕业") || html.contains("清华大学")) {
            return Err(InfoExtrasError::InvalidHtml(
            "graduation clearance HTML did not contain a recognizable clearance table".to_owned(),
        ));
        }
    }

    let total_count = steps.len();
    let completed_count = steps.iter().filter(|s| s.completed == Some(true)).count();

    Ok(GraduationClearanceStatus {
        student_info,
        steps,
        completed_count,
        total_count,
    })
}

// ----------------------------------------------------------------------------
// Internal Legacy HTTP & HTML Helpers
// ----------------------------------------------------------------------------

async fn fetch_legacy_html(
    transport: &CampusHttpTransport,
    base_url: &Url,
    relative_path: &str,
) -> Result<String, InfoExtrasError> {
    let normalized = normalize_legacy_base_url(base_url)?;
    let mut current_url = normalized
        .join(relative_path.trim_start_matches('/'))
        .map_err(|_| InfoExtrasError::InvalidBaseUrl)?;

    let mut response = None;
    for _ in 0..5 {
        let resp = transport
            .send(
                transport
                    .client()
                    .get(current_url.clone())
                    .header(ACCEPT, "text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.8"),
            )
            .await
            .map_err(|err| InfoExtrasError::Transport(err.to_string()))?;
        let st = resp.status();
        if st.is_redirection() {
            if let Some(loc) = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok()) {
                let lower = loc.to_ascii_lowercase();
                if lower.contains("id.tsinghua.edu.cn") || lower.contains("/login") || lower.contains("auth/login") {
                    response = Some(resp);
                    break;
                }
                if let Ok(next_url) = resp.url().join(loc) {
                    let allowed = next_url.host_str().is_some_and(|h| {
                        h == "tsinghua.edu.cn"
                            || h.ends_with(".tsinghua.edu.cn")
                            || next_url.host_str() == normalized.host_str()
                    });
                    if allowed {
                        current_url = next_url;
                        continue;
                    }
                }
            }
        }
        response = Some(resp);
        break;
    }
    let response = response.ok_or_else(|| {
        InfoExtrasError::Transport("legacy HTML GET exceeded redirect limit".to_owned())
    })?;

    let status = response.status();
    let final_url = response.url().clone();
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    check_legacy_response_auth(&normalized, status, &final_url, location.as_deref())?;

    let fallback_charset = default_legacy_charset(content_type.as_deref());
    let body = response
        .text_with_charset(fallback_charset)
        .await
        .map_err(|err| InfoExtrasError::Transport(err.to_string()))?;

    if body.len() > MAX_LEGACY_HTML_BYTES {
        return Err(InfoExtrasError::ResponseTooLarge);
    }

    if !status.is_success() {
        return Err(InfoExtrasError::HttpStatus(status.as_u16()));
    }

    if matches!(
        campus_html::classify_page(&body),
        PageClass::Login | PageClass::Expired
    ) || looks_like_login_html(&body)
    {
        return Err(InfoExtrasError::SessionExpired);
    }

    Ok(body)
}

fn normalize_legacy_base_url(base_url: &Url) -> Result<Url, InfoExtrasError> {
    if !matches!(base_url.scheme(), "http" | "https")
        || base_url.host_str().is_none()
        || !base_url.username().is_empty()
        || base_url.password().is_some()
        || base_url.query().is_some()
        || base_url.fragment().is_some()
        || base_url.path().contains("..")
    {
        return Err(InfoExtrasError::InvalidBaseUrl);
    }

    let mut normalized = base_url.clone();
    let path = normalized.path().trim_end_matches('/');
    let root = webvpn_mapping_root(path).unwrap_or_else(|| {
        if path.is_empty() {
            "/".to_owned()
        } else {
            format!("{path}/")
        }
    });
    normalized.set_path(&root);
    Ok(normalized)
}

fn webvpn_mapping_root(path: &str) -> Option<String> {
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    let scheme = segments.next()?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let token = segments.next()?;
    Some(format!("/{scheme}/{token}/"))
}

fn check_legacy_response_auth(
    base_url: &Url,
    status: StatusCode,
    final_url: &Url,
    location: Option<&str>,
) -> Result<(), InfoExtrasError> {
    if status == StatusCode::UNAUTHORIZED
        || status == StatusCode::FORBIDDEN
        || looks_like_login_url(final_url)
        || location.is_some_and(|loc| {
            final_url
                .join(loc)
                .ok()
                .is_some_and(|target| looks_like_login_url(&target))
        })
    {
        return Err(InfoExtrasError::SessionExpired);
    }

    if !same_origin_and_mapping(base_url, final_url) {
        return Err(InfoExtrasError::UnexpectedOrigin);
    }

    Ok(())
}

fn same_origin_and_mapping(base_url: &Url, actual_url: &Url) -> bool {
    if base_url.scheme() != actual_url.scheme()
        || base_url.host_str() != actual_url.host_str()
        || base_url.port_or_known_default() != actual_url.port_or_known_default()
    {
        return false;
    }
    if let Some(root) = webvpn_mapping_root(base_url.path()) {
        actual_url.path().starts_with(&root)
            || webvpn_mapping_root(actual_url.path()).is_some()
    } else {
        true
    }
}

fn looks_like_login_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    host == "id.tsinghua.edu.cn"
        || path.contains("/login")
        || path.contains("j_acegi_login")
        || path.contains("xklogin")
}

fn default_legacy_charset(content_type: Option<&str>) -> &'static str {
    let Some(ct) = content_type else {
        return "gbk";
    };
    let lower = ct.to_ascii_lowercase();
    if lower.contains("utf-8") || lower.contains("utf8") {
        "utf-8"
    } else {
        "gbk"
    }
}

fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

fn looks_like_login_html(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("id.tsinghua.edu.cn")
        || lower.contains("请重新登录")
        || lower.contains("session expired")
        || lower.contains("用户登录")
        || lower.contains("用户登陆超时")
}

fn ensure_valid_legacy_html(html: &str, context: &str) -> Result<(), InfoExtrasError> {
    if html.trim().is_empty() {
        return Err(InfoExtrasError::EmptyBody);
    }
    if matches!(
        campus_html::classify_page(html),
        PageClass::Login | PageClass::Expired
    ) || looks_like_login_html(html)
    {
        return Err(InfoExtrasError::SessionExpired);
    }
    let _ = context;
    Ok(())
}

fn collect_leaf_tables<'a>(document: &'a Html) -> Vec<ElementRef<'a>> {
    let table_sel = Selector::parse("table").expect("static selector");
    document
        .select(&table_sel)
        .filter(|table| !table.select(&table_sel).any(|nested| nested.id() != table.id()))
        .collect()
}

fn extract_readonly_table_rows(table: ElementRef<'_>) -> Vec<Vec<String>> {
    let tr_sel = Selector::parse("tr").expect("static selector");
    let cell_sel = Selector::parse("th, td").expect("static selector");

    let mut action_cols: HashSet<usize> = HashSet::new();
    let mut rows = Vec::new();

    for (row_idx, tr) in table.select(&tr_sel).enumerate() {
        let cells: Vec<ElementRef<'_>> = tr.select(&cell_sel).collect();
        if cells.is_empty() {
            continue;
        }
        if row_idx == 0 {
            for (c, cell) in cells.iter().enumerate() {
                let raw = normalize_whitespace(&cell.text().collect::<Vec<_>>().join(" "));
                if is_action_column_header(&raw) {
                    action_cols.insert(c);
                }
            }
        }
        let mut cleaned = Vec::with_capacity(cells.len());
        for (c, cell) in cells.iter().enumerate() {
            if action_cols.contains(&c) {
                continue;
            }
            let (text, had_action) = extract_cell_readonly_text(*cell);
            if had_action && text.is_empty() {
                continue;
            }
            cleaned.push(text);
        }
        if cleaned.iter().any(|s| !s.is_empty()) {
            rows.push(cleaned);
        }
    }

    rows
}

fn extract_key_value_fields(document: &Html) -> Vec<KeyValueField> {
    let tr_sel = Selector::parse("tr").expect("static selector");
    let cell_sel = Selector::parse("th, td").expect("static selector");

    let mut fields = Vec::new();

    for table in collect_leaf_tables(document) {
        for tr in table.select(&tr_sel) {
            let cells: Vec<ElementRef<'_>> = tr.select(&cell_sel).collect();
            if cells.len() < 2 {
                continue;
            }
            let has_th = cells.iter().any(|c| c.value().name().eq_ignore_ascii_case("th"));
            let mut idx = 0usize;
            while idx + 1 < cells.len() {
                let left = cells[idx];
                let right = cells[idx + 1];
                let left_is_th = left.value().name().eq_ignore_ascii_case("th");
                let right_is_th = right.value().name().eq_ignore_ascii_case("th");

                let left_text = extract_readonly_text(left);
                let right_text = extract_readonly_text(right);

                let looks_like_label = if has_th {
                    left_is_th && !right_is_th
                } else {
                    cells.len() % 2 == 0
                        && !left_text.is_empty()
                        && (left_text.ends_with(':')
                            || left_text.ends_with('：')
                            || left_text.chars().count() <= 12)
                };

                if looks_like_label {
                    let clean_label = left_text
                        .trim_end_matches(|c| c == ':' || c == '：')
                        .trim()
                        .to_owned();
                    if !clean_label.is_empty() && !is_action_column_header(&clean_label) {
                        fields.push(KeyValueField {
                            label: clean_label,
                            value: right_text,
                        });
                    }
                    idx += 2;
                } else {
                    idx += 1;
                }
            }
        }
    }

    fields
}

fn find_field_value(fields: &[KeyValueField], candidates: &[&str]) -> Option<String> {
    for candidate in candidates {
        let cand_lower = candidate.to_ascii_lowercase();
        if let Some(found) = fields.iter().find(|f| {
            let label = f.label.trim().to_ascii_lowercase();
            label == cand_lower || label.contains(&cand_lower)
        }) {
            let trimmed = found.value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn find_table_title(table: ElementRef<'_>, rows: &[Vec<String>]) -> Option<String> {
    let caption_sel = Selector::parse("caption").expect("static selector");
    if let Some(cap) = table
        .select(&caption_sel)
        .next()
        .map(extract_readonly_text)
        .filter(|s| !s.is_empty())
    {
        return Some(cap);
    }
    if rows.len() > 1 && rows[0].len() == 1 && !rows[0][0].is_empty() && !is_empty_state_label(&rows[0][0]) {
        return Some(rows[0][0].clone());
    }
    find_preceding_section_title(table)
}

fn get_cell_or_empty(row: &[String], col: Option<usize>) -> String {
    col.and_then(|c| row.get(c))
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

fn get_nonempty_cell(row: &[String], col: Option<usize>) -> Option<String> {
    col.and_then(|c| row.get(c))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !matches!(*s, "-" | "--" | "—" | "－"))
        .map(str::to_owned)
}

fn parse_optional_f64(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || matches!(
            trimmed.to_ascii_uppercase().as_str(),
            "-" | "--" | "—" | "–" | "－" | "N/A" | "NA" | "N.A."
        )
    {
        return None;
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn is_empty_state_row(row: &[String]) -> bool {
    let joined = normalize_whitespace(&row.join(" "));
    joined.is_empty() || is_empty_state_label(&joined)
}

fn looks_like_summary_row(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.starts_with("total")
        || lower.starts_with("gpa")
        || lower.contains("合计")
        || lower.contains("总计")
        || lower.contains("总学分")
        || lower.contains("平均学分绩")
}

fn collect_summary_pairs_from_row(row: &[String], out: &mut Vec<KeyValueField>) {
    for cell in row {
        let trimmed = cell.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed
            .split_once('：')
            .or_else(|| trimmed.split_once(':'))
        {
            let k = k.trim();
            let v = v.trim();
            if !k.is_empty() && !v.is_empty() {
                out.push(KeyValueField {
                    label: k.to_owned(),
                    value: v.to_owned(),
                });
            }
        }
    }
    if out.is_empty() && row.len() >= 2 {
        let label = row[0].trim();
        let value = row[1..].join(" ");
        let value = value.trim();
        if !label.is_empty() && !value.is_empty() {
            out.push(KeyValueField {
                label: label.to_owned(),
                value: value.to_owned(),
            });
        }
    }
}

fn parse_required_flag(text: &str) -> Option<bool> {
    let norm = text.trim().to_ascii_lowercase();
    if norm.contains("必修") || norm.contains("学位课") || norm == "是" || norm == "required" {
        Some(true)
    } else if norm.contains("选修") || norm.contains("非学位") || norm == "否" || norm == "elective" {
        Some(false)
    } else {
        None
    }
}

fn parse_completion_flag(status: &str) -> Option<bool> {
    let norm = status.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return None;
    }
    if norm.contains("未")
        || norm.contains("待")
        || norm.contains("不通过")
        || norm.contains("退回")
        || norm.contains("pending")
    {
        return Some(false);
    }
    if norm.contains("已")
        || norm.contains("通过")
        || norm.contains("完成")
        || norm.contains("无需办理")
        || norm.contains("合格")
        || norm == "是"
        || norm == "pass"
        || norm == "done"
    {
        return Some(true);
    }
    None
}

fn value_as_clean_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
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
            parse_campus_headlines(r#"[{"url":"/news/1"}]"#),
            Err(InfoExtrasError::MissingField { field: "title", .. })
        ));
        let no_url = parse_campus_headlines(r#"[{"title":"Headline Without URL"}]"#).unwrap();
        assert_eq!(no_url.len(), 1);
        assert_eq!(no_url[0].url, "");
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

    #[test]
    fn extended_zhjw_and_bylx_endpoint_constants_match_expected_paths() {
        assert_eq!(
            ZHJW_ALL_COMPLETED_GRADES_PATH,
            "/cj.cjCjbAll.do?m=yjs_yxkccj"
        );
        assert_eq!(
            ZHJW_STUDENT_STATUS_INFO_PATH,
            "/jxmh.do?m=yjs_ShowYjsXx"
        );
        assert_eq!(ZHJW_STUDENT_PHOTO_PATH, "/xsYjs.xsYjsXjb.do?m=down");
        assert_eq!(ZHJW_OPEN_OFFICE_HOURS_PATH, "/jxmhkfjl.jxmh_kfjlsjxs.do");
        assert_eq!(
            ZHJW_CET_TICKET_INFO_PATH,
            "/jxmhslj.v_xs_zpb.do?cm=getXsSljInfo"
        );
        assert_eq!(
            ZHJW_MAJOR_TRAINING_PLAN_PATH,
            "/jhYjss.vjhYjssPyfabBs.do?m=yjsGrszzyPyfa"
        );
        assert_eq!(ZHJW_THESIS_REVIEW_STATUS_PATH, "/portal3rd.do?m=sss_lwxwps");
        assert_eq!(
            ZHJW_THESIS_DEFENSE_INFO_PATH,
            "/db.v_db_sslwxxb.do?m=ssIndex&flag=1"
        );
        assert_eq!(
            ZHJW_GRADUATION_PRE_APPLY_PATH,
            "/yjsbyysq.v_yjsbyysq_xxhdb.do?cm=queryGjxx"
        );
        assert_eq!(BYLX_GRADUATION_CLEARANCE_PATH, "/lx_menu_portal3rd.jsp");
    }

    #[test]
    fn parse_all_completed_grades_html_parses_courses_and_summary() {
        let html = r#"
        <html><body>
          <table class="table">
            <tr>
              <th>学年学期</th>
              <th>课程号</th>
              <th>课序号</th>
              <th>课程名</th>
              <th>学分</th>
              <th>成绩</th>
              <th>绩点</th>
              <th>课程属性</th>
              <th>考核方式</th>
            </tr>
            <tr>
              <td>2025-2026-1</td>
              <td>80240013</td>
              <td>0</td>
              <td>高等操作系统</td>
              <td>3.0</td>
              <td>A</td>
              <td>4.0</td>
              <td>学位课</td>
              <td>考试</td>
            </tr>
            <tr>
              <td>2025-2026-1</td>
              <td>60240021</td>
              <td>1</td>
              <td>学术规范与职业伦理</td>
              <td>1.0</td>
              <td>P</td>
              <td>-</td>
              <td>必修环节</td>
              <td>考查</td>
            </tr>
            <tr>
              <td colspan="9">总学分：4.0</td>
            </tr>
          </table>
        </body></html>
        "#;

        let report = parse_all_completed_grades_html(html).expect("completed grades");
        assert_eq!(report.courses.len(), 2);
        assert_eq!(report.courses[0].course_code, "80240013");
        assert_eq!(report.courses[0].course_name, "高等操作系统");
        assert_eq!(report.courses[0].credit, 3.0);
        assert_eq!(report.courses[0].grade, "A");
        assert_eq!(report.courses[0].grade_point, Some(4.0));
        assert_eq!(report.courses[0].course_property.as_deref(), Some("学位课"));
        assert_eq!(report.courses[1].grade_point, None);
        assert_eq!(report.summary_fields.len(), 1);
        assert_eq!(report.summary_fields[0].label, "总学分");
        assert_eq!(report.summary_fields[0].value, "4.0");

        let json = serde_json::to_string(&report).expect("serialize");
        let roundtrip: CompletedGradesReport = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(roundtrip, report);
    }

    #[test]
    fn parse_student_status_info_html_extracts_metadata_pairs() {
        let html = r#"
        <html><body>
          <table class="info">
            <tr>
              <th>学号</th><td>2025210001</td>
              <th>姓名</th><td>李明</td>
            </tr>
            <tr>
              <th>性别</th><td>男</td>
              <th>所在院系</th><td>计算机科学与技术系</td>
            </tr>
            <tr>
              <th>学科专业</th><td>计算机科学与技术</td>
              <th>培养层次</th><td>硕士研究生</td>
            </tr>
            <tr>
              <th>指导教师</th><td>张教授</td>
              <th>入学年月</th><td>202509</td>
            </tr>
            <tr>
              <th>预计毕业年月</th><td>202806</td>
              <th>学籍状态</th><td>在籍</td>
            </tr>
          </table>
        </body></html>
        "#;

        let info = parse_student_status_info_html(html).expect("student status");
        assert_eq!(info.student_id.as_deref(), Some("2025210001"));
        assert_eq!(info.name.as_deref(), Some("李明"));
        assert_eq!(info.department.as_deref(), Some("计算机科学与技术系"));
        assert_eq!(info.major.as_deref(), Some("计算机科学与技术"));
        assert_eq!(info.advisor.as_deref(), Some("张教授"));
        assert_eq!(info.status.as_deref(), Some("在籍"));
        assert_eq!(info.fields.len(), 10);
    }

    #[test]
    fn validate_student_photo_bytes_accepts_jpeg_png_and_rejects_html() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let photo = validate_student_photo_bytes(&jpeg, Some("image/jpeg; charset=binary"))
            .expect("valid jpeg");
        assert_eq!(photo.content_type, "image/jpeg");
        assert_eq!(photo.bytes, jpeg);

        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
        let detected = validate_student_photo_bytes(&png, None).expect("sniff png");
        assert_eq!(detected.content_type, "image/png");

        assert_eq!(
            validate_student_photo_bytes(b"", Some("image/jpeg")),
            Err(InfoExtrasError::EmptyBody)
        );
        assert_eq!(
            validate_student_photo_bytes("<html><body>请重新登录</body></html>".as_bytes(), Some("text/html")),
            Err(InfoExtrasError::SessionExpired)
        );
        // Non-login HTML message page from zhjw (e.g. non-graduating student without photo)
        let gbk_no_photo = [
            b'<', b'h', b't', b'm', b'l', b'>', 0xCE, 0xB4, 0xD5, 0xD2, 0xB5, 0xBD, b'<', b'/',
            b'h', b't', b'm', b'l', b'>',
        ];
        assert!(matches!(
            validate_student_photo_bytes(&gbk_no_photo, Some("text/html; charset=GBK")),
            Err(InfoExtrasError::UnexpectedStructure(msg)) if msg.contains("not found")
        ));
        assert!(matches!(
            validate_student_photo_bytes(
                b"<html><body><script>alert('no record');</script></body></html>",
                Some("text/html")
            ),
            Err(InfoExtrasError::UnexpectedStructure(msg)) if msg.contains("not found")
        ));
    }

    #[test]
    fn parse_open_office_hours_html_parses_records_and_empty_state() {
        let html = r#"
        <html><body>
          <table>
            <tr>
              <th>学年学期</th>
              <th>教师姓名</th>
              <th>院系</th>
              <th>开放时间</th>
              <th>开放地点</th>
              <th>交流主题</th>
              <th>状态</th>
              <th>操作</th>
            </tr>
            <tr>
              <td>2025-2026-2</td>
              <td>王教授</td>
              <td>电子工程系</td>
              <td>周三 14:00-16:00</td>
              <td>罗姆楼 5-201</td>
              <td>科研选题交流</td>
              <td>可预约</td>
              <td><a href="javascript:book(1)">预约</a></td>
            </tr>
          </table>
        </body></html>
        "#;

        let page = parse_open_office_hours_html(html).expect("office hours");
        assert_eq!(page.records.len(), 1);
        assert_eq!(page.records[0].teacher_name, "王教授");
        assert_eq!(page.records[0].office_time, "周三 14:00-16:00");
        assert_eq!(page.records[0].location.as_deref(), Some("罗姆楼 5-201"));
        assert_eq!(page.records[0].topic.as_deref(), Some("科研选题交流"));

        let empty_html = r#"<html><body><table><tr><th>教师姓名</th><th>开放时间</th></tr><tr><td colspan="2">暂无记录</td></tr></table></body></html>"#;
        let empty = parse_open_office_hours_html(empty_html).expect("empty office hours");
        assert!(empty.records.is_empty());
    }

    #[test]
    fn parse_cet_ticket_info_html_handles_table_and_json() {
        let html = r#"
        <html><body>
          <table>
            <tr>
              <th>考次</th>
              <th>考试级别</th>
              <th>准考证号</th>
              <th>考试时间</th>
              <th>考场</th>
              <th>座位号</th>
              <th>校区</th>
            </tr>
            <tr>
              <td>2026年6月</td>
              <td>英语六级(CET-6)</td>
              <td>110030261200123</td>
              <td>2026-06-13 15:00</td>
              <td>六教6A201</td>
              <td>18</td>
              <td>主校区</td>
            </tr>
          </table>
        </body></html>
        "#;

        let info = parse_cet_ticket_info_html(html).expect("cet ticket");
        assert_eq!(info.tickets.len(), 1);
        assert_eq!(info.tickets[0].exam_level, "英语六级(CET-6)");
        assert_eq!(
            info.tickets[0].ticket_number.as_deref(),
            Some("110030261200123")
        );
        assert_eq!(info.tickets[0].exam_room.as_deref(), Some("六教6A201"));
        assert_eq!(info.tickets[0].seat_number.as_deref(), Some("18"));

        let json_payload = r#"{"result":"success","rows":[{"ksjb":"CET-6","zkzh":"110030261200999","kch":"三教3101","zwh":"05"}]}"#;
        let json_info = parse_cet_ticket_info_html(json_payload).expect("cet json");
        assert_eq!(json_info.tickets.len(), 1);
        assert_eq!(
            json_info.tickets[0].ticket_number.as_deref(),
            Some("110030261200999")
        );
    }

    #[test]
    fn parse_major_training_plan_html_extracts_metadata_and_courses() {
        let html = r#"
        <html><body>
          <h2>计算机科学与技术硕士培养方案</h2>
          <table>
            <tr><th>院系</th><td>计算机系</td><th>总学分要求</th><td>30</td></tr>
          </table>
          <table>
            <caption>学位基础课</caption>
            <tr>
              <th>课程号</th>
              <th>课程名称</th>
              <th>学分</th>
              <th>学时</th>
              <th>开课学期</th>
              <th>课程类别</th>
            </tr>
            <tr>
              <td>70240013</td>
              <td>高等算法分析</td>
              <td>3.0</td>
              <td>48</td>
              <td>秋季</td>
              <td>学位必修课</td>
            </tr>
          </table>
        </body></html>
        "#;

        let plan = parse_major_training_plan_html(html).expect("training plan");
        assert_eq!(plan.title.as_deref(), Some("计算机科学与技术硕士培养方案"));
        assert!(!plan.metadata.is_empty());
        let course_sec = plan
            .sections
            .iter()
            .find(|s| !s.courses.is_empty())
            .expect("course section");
        assert_eq!(course_sec.title, "学位基础课");
        assert_eq!(course_sec.courses.len(), 1);
        assert_eq!(course_sec.courses[0].course_code, "70240013");
        assert_eq!(course_sec.courses[0].credit, Some(3.0));
        assert_eq!(course_sec.courses[0].required, Some(true));
    }

    #[test]
    fn parse_thesis_review_status_html_extracts_reviews_and_metadata() {
        let html = r#"
        <html><body>
          <table>
            <tr><th>论文题目</th><td>面向大规模集群的分布式调度研究</td><th>评阅状态</th><td>评阅完成</td></tr>
          </table>
          <table>
            <tr>
              <th>评阅序号</th>
              <th>评阅方式</th>
              <th>送审日期</th>
              <th>返回日期</th>
              <th>评阅成绩</th>
              <th>评阅结论</th>
              <th>状态</th>
            </tr>
            <tr>
              <td>盲审专家1</td>
              <td>双盲评阅</td>
              <td>2026-04-01</td>
              <td>2026-04-20</td>
              <td>92</td>
              <td>同意答辩</td>
              <td>已返回</td>
            </tr>
            <tr>
              <td>盲审专家2</td>
              <td>双盲评阅</td>
              <td>2026-04-01</td>
              <td>2026-04-22</td>
              <td>88</td>
              <td>修改后同意答辩</td>
              <td>已返回</td>
            </tr>
          </table>
        </body></html>
        "#;

        let status = parse_thesis_review_status_html(html).expect("thesis review");
        assert_eq!(
            status.thesis_title.as_deref(),
            Some("面向大规模集群的分布式调度研究")
        );
        assert_eq!(status.overall_status.as_deref(), Some("评阅完成"));
        assert_eq!(status.reviews.len(), 2);
        assert_eq!(status.reviews[0].reviewer_label, "盲审专家1");
        assert_eq!(status.reviews[0].score.as_deref(), Some("92"));
        assert_eq!(status.reviews[1].conclusion.as_deref(), Some("修改后同意答辩"));
    }

    #[test]
    fn parse_thesis_defense_info_html_extracts_defense_details() {
        let html = r#"
        <html><body>
          <table>
            <caption>硕士学位论文答辩信息</caption>
            <tr><th>论文题目</th><td>面向大规模集群的分布式调度研究</td><th>答辩状态</th><td>已安排</td></tr>
            <tr><th>答辩时间</th><td>2026-05-28 09:00</td><th>答辩地点</th><td>FIT楼 1-312</td></tr>
            <tr><th>答辩委员会主席</th><td>陈教授</td><th>答辩秘书</th><td>赵老师</td></tr>
            <tr><th>答辩结果</th><td>全票通过</td><th>备注</th><td>-</td></tr>
          </table>
        </body></html>
        "#;

        let info = parse_thesis_defense_info_html(html).expect("thesis defense");
        assert_eq!(info.defense_status.as_deref(), Some("已安排"));
        assert_eq!(info.defense_date.as_deref(), Some("2026-05-28 09:00"));
        assert_eq!(info.defense_location.as_deref(), Some("FIT楼 1-312"));
        assert_eq!(info.committee_chair.as_deref(), Some("陈教授"));
        assert_eq!(info.secretary.as_deref(), Some("赵老师"));
        assert_eq!(info.result.as_deref(), Some("全票通过"));
    }

    #[test]
    fn parse_graduation_pre_apply_status_html_parses_fields_and_checks() {
        let html = r#"
        <html><body>
          <table>
            <tr><th>核对状态</th><td>已核对通过</td><th>预计毕业年月</th><td>202606</td></tr>
            <tr><th>学位类别</th><td>工学硕士</td><th>是否已核对</th><td>是</td></tr>
          </table>
          <table>
            <tr><th>核对项目</th><th>状态</th><th>说明</th></tr>
            <tr><td>学籍基本信息</td><td>已确认</td><td>无误</td></tr>
            <tr><td>学位照片核对</td><td>已通过</td><td>已上传采集照片</td></tr>
          </table>
        </body></html>
        "#;

        let status = parse_graduation_pre_apply_status_html(html).expect("pre-apply status");
        assert_eq!(status.apply_status.as_deref(), Some("已核对通过"));
        assert_eq!(status.expected_graduation_date.as_deref(), Some("202606"));
        assert_eq!(status.verified, Some(true));
        assert_eq!(status.checks.len(), 2);
        assert_eq!(status.checks[0].item, "学籍基本信息");
        assert_eq!(status.checks[1].status, "已通过");
    }

    #[test]
    fn parse_graduation_clearance_status_html_parses_steps_and_counts() {
        let html = r#"
        <html><body>
          <table>
            <tr><th>学号</th><td>2023210001</td><th>姓名</th><td>李明</td></tr>
          </table>
          <table>
            <tr>
              <th>办理环节</th>
              <th>办理部门</th>
              <th>办理状态</th>
              <th>办理时间</th>
              <th>备注</th>
            </tr>
            <tr>
              <td>图书馆还书</td>
              <td>图书馆</td>
              <td>已办理</td>
              <td>2026-06-10</td>
              <td>无欠书欠款</td>
            </tr>
            <tr>
              <td>宿舍退宿</td>
              <td>学生社区中心</td>
              <td>未办理</td>
              <td>-</td>
              <td>需交还钥匙</td>
            </tr>
            <tr>
              <td>财务清算</td>
              <td>财务处</td>
              <td>无需办理</td>
              <td>-</td>
              <td>无欠费</td>
            </tr>
          </table>
        </body></html>
        "#;

        let clearance = parse_graduation_clearance_status_html(html).expect("clearance");
        assert_eq!(clearance.total_count, 3);
        assert_eq!(clearance.completed_count, 2);
        assert_eq!(clearance.steps[0].step_name, "图书馆还书");
        assert_eq!(clearance.steps[0].completed, Some(true));
        assert_eq!(clearance.steps[1].step_name, "宿舍退宿");
        assert_eq!(clearance.steps[1].completed, Some(false));
        assert_eq!(clearance.steps[2].completed, Some(true));
    }

    #[test]
    fn extended_parsers_reject_empty_and_login_pages() {
        assert_eq!(
            parse_all_completed_grades_html("   "),
            Err(InfoExtrasError::EmptyBody)
        );
        assert_eq!(
            parse_student_status_info_html("<html><body>请重新登录</body></html>"),
            Err(InfoExtrasError::SessionExpired)
        );
        assert_eq!(
            parse_graduation_clearance_status_html("<html><body>id.tsinghua.edu.cn</body></html>"),
            Err(InfoExtrasError::SessionExpired)
        );
    }

    #[test]
    fn normalize_home_news_channel_id_maps_semantic_aliases_and_preserves_lmids() {
        assert_eq!(normalize_home_news_channel_id("important"), "LM_ZYGG");
        assert_eq!(normalize_home_news_channel_id(" IMPORTANT "), "LM_ZYGG");
        assert_eq!(normalize_home_news_channel_id(""), "LM_ZYGG");
        assert_eq!(normalize_home_news_channel_id("all"), "LM_ZYGG");
        assert_eq!(normalize_home_news_channel_id("office"), "LM_BGTG");
        assert_eq!(normalize_home_news_channel_id("LM_XJ_SSZHFWDTTZ"), "LM_XJ_SSZHFWDTTZ");
    }

    #[test]
    fn parse_home_news_section_handles_null_list_fields() {
        let body = r#"{"result":"success","object":{"zdList":null,"dataList":null}}"#;
        let items = parse_home_news_section(body).expect("null lists should yield empty vec");
        assert!(items.is_empty());

        let invalid = r#"{"result":"success","object":{"zdList":"not-an-array"}}"#;
        assert!(matches!(
            parse_home_news_section(invalid),
            Err(InfoExtrasError::UnexpectedStructure(_))
        ));
    }
}
