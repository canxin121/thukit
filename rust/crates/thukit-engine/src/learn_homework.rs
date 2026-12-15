//! Read-only student homework detail. Both fixed Learn routes must succeed;
//! submission, grading, download and preview endpoints are never called here.

use reqwest::{StatusCode, header::LOCATION};
use scraper::{Html, Selector};
use serde_json::Value;
use thiserror::Error;

use crate::{
    learn_client::{
        LearnClient, LearnClientError, LearnPageClassification, is_login_failure_message,
    },
    protocol::{CourseRole, ServiceId},
    session::BoundCsrfToken,
    transport::CampusHttpTransport,
};

const VIEW_PATH: &str = "/f/wlxt/kczy/zy/student/viewCj";
const DETAIL_PATH: &str = "/b/wlxt/kczy/zy/student/detail";
const MAX_TEXT: usize = 64 * 1024;
const MAX_BODY: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HomeworkAttachment {
    pub kind: &'static str,
    pub name: String,
    pub size: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HomeworkDetail {
    pub description: Option<String>,
    pub answer_content: Option<String>,
    pub submitted_content: Option<String>,
    pub grade: Option<f64>,
    pub grade_level: Option<String>,
    pub grader_name: Option<String>,
    pub grade_content: Option<String>,
    pub attachments: Vec<HomeworkAttachment>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub(crate) enum HomeworkDetailError {
    #[error("Learn homework session expired")]
    Session,
    #[error("Learn homework route or selection rejected")]
    Route,
    #[error("Learn homework network request failed")]
    Network,
    #[error("Learn homework HTTP status {0}")]
    Http(u16),
    #[error("Learn homework response was not a verified detail")]
    Response,
}

pub(crate) async fn read_homework_detail(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    csrf_parameter: &str,
    course_id: &str,
    student_id: &str,
    base_id: &str,
) -> Result<HomeworkDetail, HomeworkDetailError> {
    if learn.config().role() != CourseRole::Student
        || csrf.service() != ServiceId::Learn
        || csrf_parameter != "_csrf"
        || [course_id, student_id, base_id]
            .iter()
            .any(|value| invalid_id(value))
    {
        return Err(HomeworkDetailError::Route);
    }
    let mut view = learn
        .resolve_endpoint(VIEW_PATH)
        .map_err(|_| HomeworkDetailError::Route)?;
    view.query_pairs_mut()
        .append_pair("wlkcid", course_id)
        .append_pair("xszyid", student_id)
        .append_pair(csrf_parameter, csrf.as_csrf_token().as_str());
    let view_request = transport
        .client()
        .get(view)
        .build()
        .map_err(|_| HomeworkDetailError::Route)?;
    let view_html = fetch_exact(learn, transport, view_request).await?;
    let mut parsed = parse_homework_view(&view_html)?;

    let mut detail = learn
        .resolve_endpoint(DETAIL_PATH)
        .map_err(|_| HomeworkDetailError::Route)?;
    detail
        .query_pairs_mut()
        .append_pair(csrf_parameter, csrf.as_csrf_token().as_str());
    let detail_request = transport
        .client()
        .post(detail)
        .form(&[("id", base_id)])
        .build()
        .map_err(|_| HomeworkDetailError::Route)?;
    let detail_json = fetch_exact(learn, transport, detail_request).await?;
    // The JSON detail is the reference client's authoritative description.
    // An empty *present* msg is legitimate; a missing msg is protocol drift.
    parsed.description = parse_homework_description(&detail_json)?;
    Ok(parsed)
}

fn invalid_id(value: &str) -> bool {
    value.trim().is_empty() || value.len() > 256 || value.chars().any(char::is_control)
}

async fn fetch_exact(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    request: reqwest::Request,
) -> Result<String, HomeworkDetailError> {
    let expected = request.url().clone();
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|_| HomeworkDetailError::Network)?;
    let status = response.status();
    let final_url = response.url().clone();
    let redirect = response
        .headers()
        .get(LOCATION)
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| HomeworkDetailError::Route)?;
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BODY as u64)
    {
        return Err(HomeworkDetailError::Response);
    }
    let body = crate::telemetry::timing::read_text(response)
        .await
        .map_err(|_| HomeworkDetailError::Network)?;
    if body.len() > MAX_BODY {
        return Err(HomeworkDetailError::Response);
    }
    let mapped = learn
        .map_html_response_with_redirect(status, Some(&final_url), redirect.as_deref(), &body)
        .map_err(|error| match error {
            LearnClientError::SessionExpired => HomeworkDetailError::Session,
            _ => HomeworkDetailError::Route,
        })?;
    if matches!(
        mapped.classification,
        LearnPageClassification::LoginExpired(_)
    ) || matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
    {
        return Err(HomeworkDetailError::Session);
    }
    if final_url != expected || redirect.is_some() {
        return Err(HomeworkDetailError::Route);
    }
    if status != StatusCode::OK {
        return Err(HomeworkDetailError::Http(status.as_u16()));
    }
    Ok(body)
}

fn parse_homework_view(body: &str) -> Result<HomeworkDetail, HomeworkDetailError> {
    let document = Html::parse_document(body);
    let content = Selector::parse("div.list.calendar.clearfix > div.fl.right > div.c55")
        .map_err(|_| HomeworkDetailError::Response)?;
    let boxbox = Selector::parse("div.boxbox").map_err(|_| HomeworkDetailError::Response)?;
    let right = Selector::parse("div.right").map_err(|_| HomeworkDetailError::Response)?;
    let files =
        Selector::parse("div.list.fujian.clearfix").map_err(|_| HomeworkDetailError::Response)?;
    let link = Selector::parse("a").map_err(|_| HomeworkDetailError::Response)?;
    let size =
        Selector::parse(".fl > span[class^=color]").map_err(|_| HomeworkDetailError::Response)?;

    let blocks = document.select(&content).collect::<Vec<_>>();
    if blocks.is_empty() {
        return Err(HomeworkDetailError::Response);
    }
    let answer_content = blocks
        .get(1)
        .map(|block| clean_text(block.text()))
        .transpose()?
        .flatten();
    let submitted_content = document
        .select(&boxbox)
        .nth(1)
        .and_then(|box_node| box_node.select(&right).nth(2))
        .map(|node| clean_text(node.text()))
        .transpose()?
        .flatten();
    let mut attachments = Vec::new();
    for (index, section) in document.select(&files).enumerate() {
        let kind = match index {
            0 => "assignment",
            1 => "answer",
            2 => "submitted",
            3 => "grade",
            _ => return Err(HomeworkDetailError::Response),
        };
        if let Some(anchor) = section.select(&link).next() {
            let name = clean_text(anchor.text())?.ok_or(HomeworkDetailError::Response)?;
            let size = section
                .select(&size)
                .next()
                .map(|node| clean_text(node.text()))
                .transpose()?
                .flatten();
            attachments.push(HomeworkAttachment { kind, name, size });
        }
    }
    let (grade, grade_level, grader_name, grade_content) = parse_grading_section(&document)?;
    Ok(HomeworkDetail {
        description: None,
        answer_content,
        submitted_content,
        grade,
        grade_level,
        grader_name,
        grade_content,
        attachments,
    })
}

fn parse_grading_section(
    document: &Html,
) -> Result<(Option<f64>, Option<String>, Option<String>, Option<String>), HomeworkDetailError> {
    let boxbox = Selector::parse("div.boxbox").map_err(|_| HomeworkDetailError::Response)?;
    let list_sel = Selector::parse("div.list").map_err(|_| HomeworkDetailError::Response)?;
    let left_sel = Selector::parse("div.left").map_err(|_| HomeworkDetailError::Response)?;
    let right_sel = Selector::parse("div.right").map_err(|_| HomeworkDetailError::Response)?;
    let c55_sel = Selector::parse("div.c55").map_err(|_| HomeworkDetailError::Response)?;

    let Some(grade_box) = document.select(&boxbox).nth(2) else {
        return Ok((None, None, None, None));
    };

    let mut grade: Option<f64> = None;
    let mut grade_level: Option<String> = None;
    let mut grader_name: Option<String> = None;
    let mut grade_content: Option<String> = None;

    for row in grade_box.select(&list_sel) {
        let label = row
            .select(&left_sel)
            .next()
            .map(|n| clean_text(n.text()))
            .transpose()?
            .flatten()
            .unwrap_or_default();
        let value = row
            .select(&right_sel)
            .next()
            .map(|n| clean_text(n.text()))
            .transpose()?
            .flatten();
        let Some(val) = value else {
            continue;
        };
        if label.contains("成绩") || label.contains("分数") || label.eq_ignore_ascii_case("grade") {
            let trimmed = val.trim().trim_end_matches('分').trim();
            if let Ok(num) = trimmed.parse::<f64>() && num.is_finite() {
                if num >= 0.0 {
                    grade = Some(num);
                } else {
                    grade_level = crate::learn_todos::map_learn_grade_level_code(num.round() as i64)
                        .map(str::to_owned);
                }
            } else if !trimmed.is_empty() {
                grade_level = Some(trimmed.to_owned());
            }
        } else if label.contains("批阅人")
            || label.contains("批改人")
            || label.contains("教师")
            || label.contains("助教")
        {
            grader_name = Some(val);
        } else if label.contains("评语") || label.contains("批注") || label.eq_ignore_ascii_case("comment") {
            grade_content = Some(val);
        }
    }

    if grade_content.is_none() {
        grade_content = grade_box
            .select(&c55_sel)
            .next()
            .map(|n| clean_text(n.text()))
            .transpose()?
            .flatten();
    }

    Ok((grade, grade_level, grader_name, grade_content))
}

fn parse_homework_description(body: &str) -> Result<Option<String>, HomeworkDetailError> {
    let value: Value = serde_json::from_str(body).map_err(|_| HomeworkDetailError::Response)?;
    let root = value.as_object().ok_or(HomeworkDetailError::Response)?;
    if root.get("result").and_then(Value::as_str) != Some("success") {
        return Err(
            if root
                .get("msg")
                .and_then(Value::as_str)
                .is_some_and(is_login_failure_message)
            {
                HomeworkDetailError::Session
            } else {
                HomeworkDetailError::Response
            },
        );
    }
    let msg = root
        .get("msg")
        .and_then(Value::as_str)
        .ok_or(HomeworkDetailError::Response)?;
    if msg.len() > MAX_TEXT {
        return Err(HomeworkDetailError::Response);
    }
    let fragment = Html::parse_fragment(msg);
    clean_text(fragment.root_element().text())
}

fn clean_text<'a>(
    parts: impl Iterator<Item = &'a str>,
) -> Result<Option<String>, HomeworkDetailError> {
    let text = parts.collect::<Vec<_>>().join(" ");
    if text.len() > MAX_TEXT
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(HomeworkDetailError::Response);
    }
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok((!normalized.is_empty()).then_some(normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_homework_view_extracts_grade_grader_and_comment() {
        let html = r#"
        <html><body>
          <div class="boxbox">
            <div class="list calendar clearfix"><div class="fl right"><div class="c55">题目说明</div></div></div>
            <div class="list calendar clearfix"><div class="fl right"><div class="c55">参考答案</div></div></div>
          </div>
          <div class="boxbox">
            <div class="right">提交时间</div>
            <div class="right">状态</div>
            <div class="right">这是我的作业解答</div>
          </div>
          <div class="boxbox">
            <div class="list"><div class="left">成绩</div><div class="right">95.5 分</div></div>
            <div class="list"><div class="left">批阅人</div><div class="right">陈老师</div></div>
            <div class="list"><div class="left">评语</div><div class="right"><div class="c55">推导非常完整！</div></div></div>
          </div>
        </body></html>
        "#;
        let detail = parse_homework_view(html).expect("graded viewCj HTML should parse");
        assert_eq!(detail.answer_content.as_deref(), Some("参考答案"));
        assert_eq!(detail.submitted_content.as_deref(), Some("这是我的作业解答"));
        assert_eq!(detail.grade, Some(95.5));
        assert_eq!(detail.grade_level, None);
        assert_eq!(detail.grader_name.as_deref(), Some("陈老师"));
        assert_eq!(detail.grade_content.as_deref(), Some("推导非常完整！"));
    }
}
