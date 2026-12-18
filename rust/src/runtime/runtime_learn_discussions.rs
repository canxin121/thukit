//! Live-only discussion list and topic detail/replies for one course in the
//! current account.

use super::*;
use crate::learn_discussions::{LearnDiscussionDetail, LearnDiscussionError};

fn map_discussion_error<T>(
    runtime: &mut CampusRuntime,
    error: LearnDiscussionError,
) -> Result<T, String> {
    match error {
        LearnDiscussionError::Session => {
            runtime.invalidate_learn_session();
            runtime.fail("学习平台服务会话已过期，请重新建立")
        }
        LearnDiscussionError::Route => {
            runtime.fail("网络学堂课程讨论来源路径未确认，已停止读取")
        }
        LearnDiscussionError::Network => {
            runtime.fail("网络学堂课程讨论网络连接失败，请稍后重试")
        }
        LearnDiscussionError::Http(_) => {
            runtime.fail("网络学堂课程讨论请求失败，请稍后重试")
        }
        LearnDiscussionError::Response => {
            runtime.fail("网络学堂课程讨论数据格式未确认，请稍后重试")
        }
    }
}

async fn ensure_known_course(
    runtime: &mut CampusRuntime,
    course_id: &str,
) -> Result<(), String> {
    if !runtime
        .learn_course_ids
        .iter()
        .any(|known| known == course_id)
    {
        if !runtime.learn_course_ids.is_empty() {
            return runtime.fail("网络学堂课程不在当前真实课程列表中");
        }
        let courses = runtime.load_learn_courses().await?;
        if courses.status != "ready"
            || !courses
                .courses
                .iter()
                .any(|course| course.course_id == course_id)
        {
            return runtime.fail("网络学堂课程不在当前真实课程列表中");
        }
    }
    Ok(())
}

pub(super) async fn read(
    runtime: &mut CampusRuntime,
    course_id: String,
) -> Result<LearnDiscussionListDto, String> {
    runtime.allow_live_operation()?;
    let course_id = course_id.trim().to_owned();
    if course_id.is_empty() || course_id.len() > 256 || course_id.chars().any(char::is_control) {
        return runtime.fail("网络学堂课程 ID 无效");
    }
    let (user, source) = learn_homework_runtime::prove_source(runtime).await?;
    ensure_known_course(runtime, &course_id).await?;
    let read = match source.list_learn_discussions(&course_id).await {
        Ok(read) => read,
        Err(error) => return map_discussion_error(runtime, error),
    };
    runtime.allow_live_operation()?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Learn)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Learn)
            .user
            .as_ref()
            != Some(&user)
    {
        return runtime.fail("网络学堂账号会话未确认，请重新登录");
    }
    let complete = read.complete;
    let result = LearnDiscussionListDto {
        course_id,
        items: read
            .items
            .into_iter()
            .map(|item| LearnDiscussionDto {
                selector: item.selector,
                title: item.title,
                publisher_name: item.publisher_name,
                published_at: item.published_at,
                last_reply_at: item.last_reply_at,
                reply_count: item.reply_count,
            })
            .collect(),
        complete,
        generated_at: Utc::now().to_rfc3339(),
        source: "live".into(),
        status: if complete { "ready" } else { "partial" }.into(),
        error: (!complete)
            .then(|| "课程讨论达到单次 200 条读取上限，列表可能未完整；请到网络学堂核对".into()),
    };
    runtime.last_error = None;
    runtime.persist_resume_state_after_live_read(&user, "learn");
    Ok(result)
}

pub(super) async fn read_detail(
    runtime: &mut CampusRuntime,
    course_id: String,
    discussion_selector: String,
) -> Result<LearnDiscussionDetail, String> {
    runtime.allow_live_operation()?;
    let course_id = course_id.trim().to_owned();
    let discussion_selector = discussion_selector.trim().to_owned();
    if course_id.is_empty() || course_id.len() > 256 || course_id.chars().any(char::is_control) {
        return runtime.fail("网络学堂课程 ID 无效");
    }
    if discussion_selector.is_empty()
        || discussion_selector.len() > 256
        || discussion_selector.chars().any(char::is_control)
    {
        return runtime.fail("网络学堂讨论主题标识无效");
    }
    let (user, source) = learn_homework_runtime::prove_source(runtime).await?;
    ensure_known_course(runtime, &course_id).await?;
    let list = match source.list_learn_discussions(&course_id).await {
        Ok(list) => list,
        Err(error) => return map_discussion_error(runtime, error),
    };
    let Some(record) = list
        .items
        .into_iter()
        .find(|item| item.selector == discussion_selector || item.topic_id == discussion_selector)
    else {
        return runtime.fail("网络学堂讨论主题不在当前课程讨论列表中");
    };
    let mut detail = match crate::learn_discussions::read_discussion_detail(
        source.learn(),
        source.registrar().transport(),
        &course_id,
        &record.topic_id,
        &record.board_id,
    )
    .await
    {
        Ok(detail) => detail,
        Err(error) => return map_discussion_error(runtime, error),
    };
    runtime.allow_live_operation()?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Learn)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Learn)
            .user
            .as_ref()
            != Some(&user)
    {
        return runtime.fail("网络学堂账号会话未确认，请重新登录");
    }
    detail.board_name = record.board_name;
    detail.view_count = record.view_count;
    if detail.author_name.is_empty() {
        detail.author_name = record.publisher_name;
    }
    if detail.published_at.is_empty() {
        detail.published_at = record.published_at;
    }
    runtime.last_error = None;
    runtime.persist_resume_state_after_live_read(&user, "learn");
    Ok(detail)
}

impl CampusRuntime {
    /// Reads one course discussion topic and its replies from the current
    /// proven Learn session. `discussion_selector` matches the `selector`
    /// returned by `load_learn_discussions`.
    pub(crate) async fn load_learn_discussion_detail(
        &mut self,
        course_id: String,
        discussion_selector: String,
    ) -> Result<LearnDiscussionDetail, String> {
        crate::telemetry::observe(
            "learn",
            "load_learn_discussion_detail",
            read_detail(self, course_id, discussion_selector),
        )
        .await
    }
}
