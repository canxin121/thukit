//! Read-only course discussion topics and topic detail/replies through the
//! proven Learn session. Upstream topic, board, and reply IDs never cross the
//! Flutter bridge.

use std::collections::HashSet;

use reqwest::{StatusCode, header::LOCATION};
use scraper::{ElementRef, Html, Selector};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::{
    learn_client::{
        LearnClient, LearnClientError, LearnPageClassification, decode_learn_html,
        is_login_failure_message,
    },
    protocol::ServiceId,
    session::BoundCsrfToken,
    transport::CampusHttpTransport,
};

const STUDENT_PATH: &str = "/b/wlxt/bbs/bbs_tltb/student/kctlList";
const DETAIL_PATH: &str = "/f/wlxt/bbs/bbs_tltb/student/viewTlById";
const LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LearnDiscussionRecord {
    pub selector: String,
    pub topic_id: String,
    pub board_id: String,
    pub board_name: Option<String>,
    pub title: String,
    pub publisher_name: String,
    pub published_at: String,
    pub last_reply_at: Option<String>,
    pub reply_count: u32,
    pub view_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LearnDiscussionRead {
    pub items: Vec<LearnDiscussionRecord>,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LearnDiscussionReply {
    pub selector: String,
    pub floor: Option<u32>,
    pub author_name: String,
    pub published_at: String,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LearnDiscussionDetail {
    pub course_id: String,
    pub selector: String,
    pub title: String,
    pub board_name: Option<String>,
    pub author_name: String,
    pub published_at: String,
    pub content: String,
    pub reply_count: u32,
    pub view_count: u32,
    pub replies: Vec<LearnDiscussionReply>,
}

#[derive(Debug, Error)]
pub(crate) enum LearnDiscussionError {
    #[error("Learn discussion session expired")]
    Session,
    #[error("Learn discussion route or CSRF proof rejected")]
    Route,
    #[error("Learn discussion network request failed")]
    Network,
    #[error("Learn discussion HTTP status {0}")]
    Http(u16),
    #[error("Learn discussion response was not a verified list")]
    Response,
}

pub(crate) async fn read_course_discussions(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    csrf_parameter: &str,
    course_id: &str,
) -> Result<LearnDiscussionRead, LearnDiscussionError> {
    if csrf.service() != ServiceId::Learn
        || csrf_parameter != "_csrf"
        || course_id.is_empty()
        || course_id.len() > 256
        || course_id.chars().any(char::is_control)
    {
        return Err(LearnDiscussionError::Route);
    }
    let path = STUDENT_PATH;
    let mut url = learn
        .resolve_endpoint(path)
        .map_err(|_| LearnDiscussionError::Route)?;
    url.query_pairs_mut()
        .append_pair("wlkcid", course_id)
        .append_pair("size", "200")
        .append_pair(csrf_parameter, csrf.as_csrf_token().as_str());
    let request = transport
        .client()
        .get(url.clone())
        .build()
        .map_err(|_| LearnDiscussionError::Route)?;
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|_| LearnDiscussionError::Network)?;
    let status = response.status();
    let final_url = response.url().clone();
    let redirect = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = crate::telemetry::timing::read_text(response)
        .await
        .map_err(|_| LearnDiscussionError::Network)?;
    let mapped = learn
        .map_html_response_with_redirect(status, Some(&final_url), redirect.as_deref(), &body)
        .map_err(|error| match error {
            LearnClientError::SessionExpired => LearnDiscussionError::Session,
            _ => LearnDiscussionError::Route,
        })?;
    if matches!(
        mapped.classification,
        LearnPageClassification::LoginExpired(_)
    ) {
        return Err(LearnDiscussionError::Session);
    }
    if final_url != url || redirect.is_some() {
        return Err(LearnDiscussionError::Route);
    }
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(LearnDiscussionError::Session);
    }
    if status != StatusCode::OK {
        return Err(LearnDiscussionError::Http(status.as_u16()));
    }
    parse_discussion_list(&body, course_id)
}

pub(crate) async fn read_discussion_detail(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    course_id: &str,
    topic_id: &str,
    board_id: &str,
) -> Result<LearnDiscussionDetail, LearnDiscussionError> {
    if course_id.is_empty()
        || course_id.len() > 256
        || course_id.chars().any(char::is_control)
        || topic_id.is_empty()
        || topic_id.len() > 256
        || topic_id.chars().any(char::is_control)
        || board_id.len() > 256
        || board_id.chars().any(char::is_control)
    {
        return Err(LearnDiscussionError::Route);
    }
    let mut url = learn
        .resolve_endpoint(DETAIL_PATH)
        .map_err(|_| LearnDiscussionError::Route)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("wlkcid", course_id)
            .append_pair("id", topic_id)
            .append_pair("tabbh", "1");
        if !board_id.is_empty() {
            pairs.append_pair("bqid", board_id);
        }
    }
    let request = transport
        .client()
        .get(url.clone())
        .build()
        .map_err(|_| LearnDiscussionError::Route)?;
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|_| LearnDiscussionError::Network)?;
    let status = response.status();
    let final_url = response.url().clone();
    let redirect = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = crate::telemetry::timing::read_text(response)
        .await
        .map_err(|_| LearnDiscussionError::Network)?;
    let mapped = learn
        .map_html_response_with_redirect(status, Some(&final_url), redirect.as_deref(), &body)
        .map_err(|error| match error {
            LearnClientError::SessionExpired => LearnDiscussionError::Session,
            _ => LearnDiscussionError::Route,
        })?;
    if matches!(
        mapped.classification,
        LearnPageClassification::LoginExpired(_)
    ) {
        return Err(LearnDiscussionError::Session);
    }
    if final_url != url || redirect.is_some() {
        return Err(LearnDiscussionError::Route);
    }
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(LearnDiscussionError::Session);
    }
    if status != StatusCode::OK {
        return Err(LearnDiscussionError::Http(status.as_u16()));
    }
    parse_discussion_detail_html(&body, course_id, topic_id, board_id)
}

pub(crate) fn parse_discussion_list(
    body: &str,
    course_id: &str,
) -> Result<LearnDiscussionRead, LearnDiscussionError> {
    let value: Value = serde_json::from_str(body).map_err(|_| LearnDiscussionError::Response)?;
    let root = value.as_object().ok_or(LearnDiscussionError::Response)?;
    if root.get("result").and_then(Value::as_str) != Some("success") {
        let message = root
            .get("msg")
            .or_else(|| root.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        return Err(if is_login_failure_message(message) {
            LearnDiscussionError::Session
        } else {
            LearnDiscussionError::Response
        });
    }
    let object = root
        .get("object")
        .and_then(Value::as_object)
        .ok_or(LearnDiscussionError::Response)?;
    let rows = object
        .get("resultsList")
        .or_else(|| object.get("aaData"))
        .and_then(Value::as_array)
        .ok_or(LearnDiscussionError::Response)?;
    if rows.len() > LIMIT {
        return Err(LearnDiscussionError::Response);
    }
    let mut seen = HashSet::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.as_object().ok_or(LearnDiscussionError::Response)?;
        let id = optional(row, "id")?
            .or(optional(row, "tltid")?)
            .ok_or(LearnDiscussionError::Response)?;
        let board_id = optional(row, "bqid")?.unwrap_or_default();
        let board_name = optional(row, "bqmc")?.map(|value| decode_learn_html(&value));
        if required(row, "wlkcid")? != course_id {
            return Err(LearnDiscussionError::Response);
        }
        let title = decode_learn_html(&required(row, "bt")?);
        if title.trim().is_empty() || title.len() > 1024 || title.chars().any(char::is_control) {
            return Err(LearnDiscussionError::Response);
        }
        let publisher_name = decode_learn_html(&required(row, "fbrxm")?);
        if publisher_name.trim().is_empty()
            || publisher_name.len() > 256
            || publisher_name.chars().any(char::is_control)
        {
            return Err(LearnDiscussionError::Response);
        }
        let published_at = required(row, "fbsj")?;
        let last_reply_at = optional(row, "zhhfsj")?;
        let reply_count = parse_u32_field(row, "hfcs").ok_or(LearnDiscussionError::Response)?;
        let view_count = parse_u32_field(row, "djs").unwrap_or(0);
        let selector = crate::learn_todos::stable_uuid(
            "learn-discussion",
            &serde_json::to_string(&(course_id, &id, &board_id))
                .map_err(|_| LearnDiscussionError::Response)?,
        )
        .to_string();
        if !seen.insert(selector.clone()) {
            return Err(LearnDiscussionError::Response);
        }
        items.push(LearnDiscussionRecord {
            selector,
            topic_id: id,
            board_id,
            board_name,
            title,
            publisher_name,
            published_at,
            last_reply_at,
            reply_count,
            view_count,
        });
    }
    Ok(LearnDiscussionRead {
        complete: items.len() < LIMIT,
        items,
    })
}

pub(crate) fn parse_discussion_detail_html(
    body: &str,
    course_id: &str,
    topic_id: &str,
    board_id: &str,
) -> Result<LearnDiscussionDetail, LearnDiscussionError> {
    let document = Html::parse_document(body);
    let detail_sel = Selector::parse("div.detail").expect("valid selector");
    let detail_root = document
        .select(&detail_sel)
        .next()
        .ok_or(LearnDiscussionError::Response)?;

    let title_span_sel =
        Selector::parse("#tlbt p.zht span, .tlbt p.zht span").expect("valid selector");
    let title_fallback_sel =
        Selector::parse("#tlbt .zht, .tlbt .zht").expect("valid selector");
    let title = detail_root
        .select(&title_span_sel)
        .next()
        .or_else(|| detail_root.select(&title_fallback_sel).next())
        .map(|el| {
            el.value()
                .attr("title")
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(decode_learn_html)
                .unwrap_or_else(|| normalize_html_text(el))
        })
        .filter(|value| !value.is_empty())
        .ok_or(LearnDiscussionError::Response)?;

    let op_sel = Selector::parse("div.louzhuu").expect("valid selector");
    let name_sel = Selector::parse(".left p.name, p.name").expect("valid selector");
    let time_sel = Selector::parse("p.times span.time, span.time").expect("valid selector");
    let right_sel = Selector::parse(".right").expect("valid selector");

    let (author_name, published_at, content) = if let Some(op) = detail_root.select(&op_sel).next()
    {
        let author = op
            .select(&name_sel)
            .next()
            .map(normalize_html_text)
            .unwrap_or_default();
        let raw_time = op
            .select(&time_sel)
            .next()
            .map(normalize_html_text)
            .unwrap_or_default();
        let time = strip_floor_prefix(&raw_time);
        let content = op
            .select(&right_sel)
            .next()
            .map(extract_post_body)
            .unwrap_or_default();
        (author, time, content)
    } else {
        return Err(LearnDiscussionError::Response);
    };

    let replies_container_sel = Selector::parse("#firstHfItems").expect("valid selector");
    let reply_item_sel = Selector::parse("div.list").expect("valid selector");
    let item_cont_sel = Selector::parse(".item_cont").expect("valid selector");
    let p_nr_sel = Selector::parse("p[name=\"p_nr\"]").expect("valid selector");
    let floor_sel = Selector::parse("span[name=\"lc\"]").expect("valid selector");

    let mut replies = Vec::new();
    let mut seen_replies = HashSet::new();
    if let Some(container) = detail_root.select(&replies_container_sel).next() {
        for (idx, item) in container.select(&reply_item_sel).enumerate() {
            let raw_id = item
                .value()
                .attr("id")
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| v.strip_prefix("item_").unwrap_or(v).to_owned())
                .unwrap_or_else(|| format!("reply-{}", idx + 1));
            let reply_author = item
                .select(&name_sel)
                .next()
                .map(normalize_html_text)
                .unwrap_or_default();
            let floor = item
                .select(&floor_sel)
                .next()
                .and_then(|el| normalize_html_text(el).parse::<u32>().ok());
            let raw_reply_time = item
                .select(&time_sel)
                .next()
                .map(normalize_html_text)
                .unwrap_or_default();
            let reply_time = strip_floor_prefix(&raw_reply_time);

            let reply_content = if let Some(cont) = item.select(&item_cont_sel).next() {
                let nr_parts: Vec<String> = cont
                    .select(&p_nr_sel)
                    .map(normalize_html_text)
                    .filter(|s| !s.is_empty())
                    .collect();
                if !nr_parts.is_empty() {
                    nr_parts.join("\n")
                } else {
                    normalize_html_text(cont)
                }
            } else {
                item.select(&right_sel)
                    .next()
                    .map(extract_post_body)
                    .unwrap_or_default()
            };

            let reply_selector = crate::learn_todos::stable_uuid(
                "learn-discussion-reply",
                &serde_json::to_string(&(course_id, topic_id, &raw_id))
                    .map_err(|_| LearnDiscussionError::Response)?,
            )
            .to_string();
            if seen_replies.insert(reply_selector.clone()) {
                replies.push(LearnDiscussionReply {
                    selector: reply_selector,
                    floor,
                    author_name: reply_author,
                    published_at: reply_time,
                    content: reply_content,
                });
            }
        }
    }

    let selector = crate::learn_todos::stable_uuid(
        "learn-discussion",
        &serde_json::to_string(&(course_id, topic_id, board_id))
            .map_err(|_| LearnDiscussionError::Response)?,
    )
    .to_string();
    let reply_count = u32::try_from(replies.len()).unwrap_or(u32::MAX);

    Ok(LearnDiscussionDetail {
        course_id: course_id.to_owned(),
        selector,
        title,
        board_name: None,
        author_name,
        published_at,
        content,
        reply_count,
        view_count: 0,
        replies,
    })
}

fn extract_post_body(right: ElementRef<'_>) -> String {
    let mut lines = Vec::new();
    for child in right.children() {
        if let Some(el) = ElementRef::wrap(child) {
            let tag = el.value().name();
            if matches!(tag, "script" | "style" | "button" | "input") {
                continue;
            }
            let classes: Vec<&str> = el.value().classes().collect();
            if classes
                .iter()
                .any(|c| matches!(*c, "times" | "hf" | "cz" | "operate" | "second_hf"))
            {
                continue;
            }
            let text = normalize_html_text(el);
            if !text.is_empty() {
                lines.push(text);
            }
        } else if let Some(text) = child.value().as_text() {
            let cleaned = decode_learn_html(text).trim().to_owned();
            if !cleaned.is_empty() {
                lines.push(cleaned);
            }
        }
    }
    lines.join("\n")
}

fn strip_floor_prefix(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((_, rest)) = trimmed.split_once("楼主：") {
        return rest.trim().to_owned();
    }
    if let Some((_, rest)) = trimmed.split_once("楼主:") {
        return rest.trim().to_owned();
    }
    if let Some((_, rest)) = trimmed.split_once("楼：") {
        return rest.trim().to_owned();
    }
    if let Some((_, rest)) = trimmed.split_once("楼:") {
        return rest.trim().to_owned();
    }
    trimmed.to_owned()
}

fn normalize_html_text(element: ElementRef<'_>) -> String {
    let raw: String = element.text().collect();
    let decoded = decode_learn_html(&raw);
    decoded
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

fn parse_u32_field(row: &Map<String, Value>, key: &str) -> Option<u32> {
    match row.get(key) {
        Some(Value::Number(value)) => value.as_u64().and_then(|value| u32::try_from(value).ok()),
        Some(Value::String(value)) => value.trim().parse::<u32>().ok(),
        _ => None,
    }
    .filter(|count| *count <= 1_000_000)
}

fn required(row: &Map<String, Value>, key: &str) -> Result<String, LearnDiscussionError> {
    optional(row, key)?
        .filter(|value| !value.is_empty())
        .ok_or(LearnDiscussionError::Response)
}

fn optional(row: &Map<String, Value>, key: &str) -> Result<Option<String>, LearnDiscussionError> {
    let text = match row.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(value)) => value.trim().to_owned(),
        Some(Value::Number(value)) => value.to_string(),
        _ => return Err(LearnDiscussionError::Response),
    };
    if text.len() > 8192 || text.chars().any(char::is_control) {
        return Err(LearnDiscussionError::Response);
    }
    Ok((!text.is_empty()).then_some(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_kctl_list_json_from_digital_geometry_course() {
        let json = r#"{
            "result": "success",
            "msg": null,
            "object": {
                "total": 1,
                "start": 0,
                "size": 200,
                "resultsList": [{
                    "wlkcid": "2026-2027-1152230334",
                    "kcm": "数字几何处理",
                    "tltid": "26ef84e8a13dda7b01a13f75016619ab",
                    "bt": "大作业组队",
                    "wtnr": null,
                    "wtnr_str": "",
                    "fbrxm": "李蜀鹃",
                    "fbsj": "2026-10-15 20:06:35",
                    "djs": 113,
                    "hfcs": 10,
                    "zhhfrxm": "李蜀鹃",
                    "zhhfsj": "2026-10-24 13:54:36",
                    "sfzd": "否",
                    "bqid": "INITTL152241906",
                    "bqmc": "一般讨论区",
                    "id": "26ef84e8a13dda7b01a13f75016619ab"
                }]
            }
        }"#;

        let parsed = parse_discussion_list(json, "2026-2027-1152230334").expect("valid list");
        assert!(parsed.complete);
        assert_eq!(parsed.items.len(), 1);
        let item = &parsed.items[0];
        assert_eq!(item.topic_id, "26ef84e8a13dda7b01a13f75016619ab");
        assert_eq!(item.board_id, "INITTL152241906");
        assert_eq!(item.board_name.as_deref(), Some("一般讨论区"));
        assert_eq!(item.title, "大作业组队");
        assert_eq!(item.publisher_name, "李蜀鹃");
        assert_eq!(item.published_at, "2026-10-15 20:06:35");
        assert_eq!(item.last_reply_at.as_deref(), Some("2026-10-24 13:54:36"));
        assert_eq!(item.reply_count, 10);
        assert_eq!(item.view_count, 113);
    }

    #[test]
    fn parses_live_view_tl_by_id_html_topic_and_replies() {
        let html = r#"
        <html><body>
        <div class="detail">
          <div class="tlbt" id="tlbt">
            <p class="zht"><i class="ht">话题</i><span title="大作业组队">大作业组队</span></p>
          </div>
          <div class="list lists clearfix louzhuu">
            <div class="left"><p class="name">李蜀鹃</p></div>
            <div class="right">
              <p>请同学们在本帖下自由组队，每组 2-3 人。</p>
              <p class="times"><span class="time">楼主： 2026-10-15 20:06</span></p>
            </div>
          </div>
          <div id="firstHfItems">
            <div id="item_reply001" class="list lists clearfix">
              <div class="left"><p class="name">邹作休</p></div>
              <div class="right">
                <div class="item_cont">
                  <p name="p_nr">寻找大作业队友，熟悉 C++ / OpenGL。</p>
                </div>
                <p class="times"><span class="time"><span name="lc">1</span>楼：2026-10-16 17:59</span></p>
              </div>
            </div>
            <div id="item_reply002" class="list lists clearfix">
              <div class="left"><p class="name">李蜀鹃</p></div>
              <div class="right">
                <div class="item_cont">
                  <p name="p_nr">收到，请在截止前提交分组名单。</p>
                </div>
                <p class="times"><span class="time"><span name="lc">2</span>楼：2026-10-24 13:54</span></p>
              </div>
            </div>
          </div>
        </div>
        </body></html>
        "#;

        let detail = parse_discussion_detail_html(
            html,
            "2026-2027-1152230334",
            "26ef84e8a13dda7b01a13f75016619ab",
            "INITTL152241906",
        )
        .expect("valid detail");

        assert_eq!(detail.course_id, "2026-2027-1152230334");
        assert_eq!(detail.title, "大作业组队");
        assert_eq!(detail.author_name, "李蜀鹃");
        assert_eq!(detail.published_at, "2026-10-15 20:06");
        assert_eq!(detail.content, "请同学们在本帖下自由组队，每组 2-3 人。");
        assert_eq!(detail.reply_count, 2);
        assert_eq!(detail.replies.len(), 2);
        assert_eq!(detail.replies[0].floor, Some(1));
        assert_eq!(detail.replies[0].author_name, "邹作休");
        assert_eq!(detail.replies[0].published_at, "2026-10-16 17:59");
        assert_eq!(detail.replies[0].content, "寻找大作业队友，熟悉 C++ / OpenGL。");
        assert_eq!(detail.replies[1].floor, Some(2));
        assert_eq!(detail.replies[1].author_name, "李蜀鹃");
        assert_eq!(detail.replies[1].published_at, "2026-10-24 13:54");
    }

    #[test]
    fn parses_live_view_tl_by_id_with_script_template_and_reply_forms() {
        let html = r#"
        <html><body>
        <script type="text/html" id="searchconspt">
          <div class="detail clearfix"><p>ignored template</p></div>
        </script>
        <div class="detail">
          <div class="tlbtparent">
            <div class="tlbt clearfix" id="tlbt">
              <p class="zht"><i class="ht">话题</i><span title="大作业组队">大作业组队</span></p>
            </div>
          </div>
          <div class="list lists clearfix louzhuu">
            <div class=" left"><p class="name" style="">李蜀鹃</p></div>
            <div class=" right">
              <p></p><p>请组队的同学回帖完成组队，课程作业最多三人组队。</p>
              <p>格式：&nbsp;姓名1&nbsp; 学号1&nbsp; 姓名2&nbsp; 学号2&nbsp; 姓名3&nbsp; 学号3</p>
              <p>由于开题从<strong>第七周</strong>开始，请同学们务必在第6周周五(10月23日)前完成回帖。</p><p></p>
              <p class="11 times reply-btn clearfix">
                <span class="louzhu yilou reply"><a href="javascript:void(0);" id="answerFirstLink">回复</a></span>
                <span class="time question-answer">楼主： <span style="color: #777">2026-10-15 20:06</span></span>
              </p>
            </div>
          </div>
          <div id="firstHfItems">
            <div id="item_154253135" class="list lists clearfix">
              <div class=" left"><p class="name" style="">邹作休</p></div>
              <div class="right">
                <div class="item_cont">
                  <p></p>
                  <p name="p_nr">邹作休 2025312351 梅炳寅 2025213366</p>
                </div>
                <p class="times reply-btn noreply clearfix">
                  <span class="louzhu yilou reply"><a class="huifu" id="3">回复</a></span>
                  <span class="time"><span name="lc">1</span>楼：2026-10-16 17:59</span>
                </p>
                <div class="huifu_cont panel" id="mypanel">
                  <div id="hfItems_154253135" class="items"></div>
                  <form action="" id="editAnswerFormId_154253135" method="post">
                    <textarea name="nr"></textarea>
                  </form>
                </div>
              </div>
            </div>
          </div>
        </div>
        </body></html>
        "#;

        let detail = parse_discussion_detail_html(
            html,
            "2026-2027-1152230334",
            "26ef84e8a13dda7b01a13f75016619ab",
            "INITTL152241906",
        )
        .expect("live detail HTML should parse");

        assert_eq!(detail.title, "大作业组队");
        assert_eq!(detail.author_name, "李蜀鹃");
        assert_eq!(detail.published_at, "2026-10-15 20:06");
        assert!(detail.content.contains("请组队的同学回帖完成组队"));
        assert!(detail.content.contains("第七周"));
        assert!(!detail.content.contains("楼主："));
        assert_eq!(detail.replies.len(), 1);
        assert_eq!(detail.replies[0].floor, Some(1));
        assert_eq!(detail.replies[0].author_name, "邹作休");
        assert_eq!(detail.replies[0].published_at, "2026-10-16 17:59");
        assert_eq!(detail.replies[0].content, "邹作休 2025312351 梅炳寅 2025213366");
    }

    #[test]
    fn parses_live_zero_reply_topic_with_attachment_block() {
        let html = r#"
        <html><body>
        <div class="detail">
          <div class="tlbt clearfix" id="tlbt">
            <p class="zht"><i class="ht">话题</i><span title="汇报顺序">汇报顺序</span></p>
          </div>
          <div class="list lists clearfix louzhuu">
            <div class=" left"><p class="name">李朴达</p></div>
            <div class=" right">
              <p></p><p>汇报顺序见附件</p><p></p>
              <div class="download-file">
                <div class="txt fl"><span class="ftitle">课程项目汇报评分表.pdf</span></div>
              </div>
              <p class="11 times reply-btn clearfix">
                <span class="time question-answer">楼主： <span style="color: #777">2026-12-04 16:39</span></span>
              </p>
            </div>
          </div>
          <div id="firstHfItems"></div>
        </div>
        </body></html>
        "#;

        let detail = parse_discussion_detail_html(
            html,
            "2026-2027-1152230340",
            "26ef84e7a20cc7c701a240356dde548d",
            "INITTL152241912",
        )
        .expect("zero-reply detail HTML should parse");

        assert_eq!(detail.title, "汇报顺序");
        assert_eq!(detail.author_name, "李朴达");
        assert_eq!(detail.published_at, "2026-12-04 16:39");
        assert!(detail.content.contains("汇报顺序见附件"));
        assert!(detail.content.contains("课程项目汇报评分表.pdf"));
        assert!(detail.replies.is_empty());
        assert_eq!(detail.reply_count, 0);
    }
}
