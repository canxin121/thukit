//! Read-only THOS task lists, independently implemented from THU Info's
//! thos-services.ts protocol. Every request uses the caller's shared transport.

use std::collections::{HashMap, HashSet};

use reqwest::{StatusCode, Url, header::LOCATION};
use serde_json::{Map, Value, json};

use crate::{
    api::thos::{
        ThosCollectedServiceItemDto, ThosCollectedServicesDto, ThosFilterMetadataDto,
        ThosFilterOptionDto, ThosFilterSceneDto, ThosHistoryEntryDto, ThosPhaseStepDto,
        ThosPhaseStepItemDto, ThosServiceDto, ThosServiceReminderDto, ThosServicesDto,
        ThosTaskDto, ThosTaskHistoryDto, ThosTaskListDto,
    },
    read::{IncompleteReason, ReadCoverage},
    service_hall::{PendingTasks, Task as ServiceHallTask},
    transport::CampusHttpTransport,
};

pub(crate) const ROAM_ID: &str = "56B13DDF68BB3DEA13D98E1E3E776D3E";
pub(crate) const MAPPING: &str =
    "77726476706e69737468656265737421e4ff4e8f69247b59700f81b9991b2631ca359dd4";
const COUNTS: &str = "/fp/fp/formHome/allNum";
const TODO: &str = "/fp/fp/taskcenter/getDBSXList";
const ACTIVE: &str = "/fp/fp/myserviceapply/getZBSXList";
const SERVICES: &str = "/fp/fp/formHome/AllSvsByConditionpage";
const COMPLETED: &str = "/fp/fp/myserviceapply/getBJSXList";
const DRAFTS: &str = "/fp/fp/draft/pageDraft";
const UNREAD: &str = "/fp/fp/carboncopy/getDYSXList";
const PHASES: &str = "/fp/fp/aggregation/getAggItemList";
const PHASE_STEPS: &str = "/fp/fp/aggregation/getActWork";
const SELECT_ONE: &str = "/fp/fp/Uniformcommon/selectOnePresetData";
const TASK_HISTORY: &str = "/fp/fp/taskcenter/getPageHistoryList";
const COLLECTED_SERVICES: &str = "/fp/fp/svscenter/openMyCollectService";
const COLLECT_SERVICE: &str = "/fp/fp/formHome/collectService";
const DECOLLECT_SERVICE: &str = "/fp/fp/formHome/deCollectService";
const FILTER_UNITS: &str = "/fp/fp/category/getServiceUnitName";
const FILTER_CATEGORIES: &str = "/fp/fp/category/getTypeList";
const FILTER_SCENES: &str = "/fp/fp/category/getDataList";
const RECENT_SEARCHES: &str = "/fp/fp/formHome/getRecentSearchTerms";
const SERVICE_REMINDER: &str = "/fp/fp/formHome/getReminderInfo";
const ABORT_TASK: &str = "/fp/fp/myserviceapply/doAbort";
const DELETE_DRAFT: &str = "/fp/fp/serveapply/cleanTempData";
const MARK_UNREAD_READ: &str = "/fp/fp/carboncopy/addRead";
const MARK_ALL_UNREAD_READ: &str = "/fp/fp/carboncopy/allRead";
const SUBMIT_COMMENT: &str = "/fp/fp/svscomment/star";
/// The service's own identifier for the "one course result" preset.  It is a
/// preset name, not a credential, and it is a body parameter rather than part
/// of any URL.
const COURSE_SCORE_PRESET_KEY: &str = "103765749452800";
const MAX_PAGES: u32 = 100;
const MAX_BODY: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThosError {
    Session,
    Network,
    Http,
    Route,
    Response,
    Business,
    /// The caller's course number is not one this client will send.
    InvalidInput,
}

impl ThosError {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Session => "网上服务大厅会话已失效，请重新建立登录会话",
            Self::Network => "网上服务大厅网络连接失败，请稍后重试",
            Self::Http => "网上服务大厅请求失败，请稍后重试",
            Self::Route => "网上服务大厅返回了未允许的地址，已停止读取",
            Self::Response => "网上服务大厅待办数据格式未确认，请稍后重试",
            Self::Business => "网上服务大厅未能完成待办查询，请稍后重试",
            Self::InvalidInput => "课程号格式未确认，已停止查询",
        }
    }

    /// Folds one course-score failure back into this client's error, so the
    /// Runtime keeps a single place that classifies service-hall transport
    /// failures.
    fn from_course_score(error: crate::course_score::CourseScoreError) -> Self {
        use crate::course_score::CourseScoreError;
        match error {
            CourseScoreError::Transport(error) => error,
            // A username that is not a student id is a session-level problem,
            // not a caller argument: the Runtime's bound account is what the
            // query cannot use.
            CourseScoreError::NotAStudentId => Self::Session,
            CourseScoreError::InvalidInput => Self::InvalidInput,
            CourseScoreError::Response => Self::Response,
        }
    }
}

#[derive(Clone)]
pub(crate) struct ThosClient {
    base: Url,
    transport: CampusHttpTransport,
}

#[derive(Clone, Copy)]
pub(crate) struct ThosCounts {
    pub todo: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Task {
    process: String,
    key: String,
    actionable: bool,
    dto: ThosTaskDto,
}

struct PageSet {
    tasks: Vec<Task>,
    total: u32,
    complete: bool,
}

pub(crate) struct TaskListRead {
    pub dto: ThosTaskListDto,
    pub phase_selectors: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThosListKind {
    Completed,
    Drafts,
    Unread,
    Phases,
}

impl ThosListKind {
    pub(crate) fn parse(value: &str) -> Result<Self, ThosError> {
        match value {
            "completed" => Ok(Self::Completed),
            "drafts" => Ok(Self::Drafts),
            "unread" => Ok(Self::Unread),
            "phases" => Ok(Self::Phases),
            _ => Err(ThosError::Route),
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Drafts => "drafts",
            Self::Unread => "unread",
            Self::Phases => "phases",
        }
    }

    fn endpoint(self) -> &'static str {
        match self {
            Self::Completed => COMPLETED,
            Self::Drafts => DRAFTS,
            Self::Unread => UNREAD,
            Self::Phases => PHASES,
        }
    }

    fn page_size(self) -> usize {
        match self {
            Self::Completed => 50,
            Self::Drafts | Self::Unread | Self::Phases => 10,
        }
    }
}

fn service_hall_task(task: ThosTaskDto) -> ServiceHallTask {
    ServiceHallTask::from_verified(
        task.id,
        task.title,
        task.status,
        task.node,
        task.date,
        task.progress,
    )
    .with_details(
        task.proc_inst_id,
        task.service_id,
        task.workitem_id,
        task.star_rating,
        task.summary,
    )
}

impl ThosClient {
    pub(crate) fn new(webvpn: &Url, transport: CampusHttpTransport) -> Result<Self, ThosError> {
        let mut base = webvpn.clone();
        if !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || (!crate::request_gate::is_loopback(&base)
                && (base.scheme() != "https"
                    || base.host_str() != Some("webvpn.tsinghua.edu.cn")
                    || base.port().is_some()))
        {
            return Err(ThosError::Route);
        }
        base.set_path(&format!("/https/{MAPPING}"));
        Ok(Self { base, transport })
    }

    fn endpoint(&self, path: &str) -> Result<Url, ThosError> {
        if ![
            COUNTS,
            TODO,
            ACTIVE,
            SERVICES,
            COMPLETED,
            DRAFTS,
            UNREAD,
            PHASES,
            PHASE_STEPS,
            SELECT_ONE,
            TASK_HISTORY,
            COLLECTED_SERVICES,
            COLLECT_SERVICE,
            DECOLLECT_SERVICE,
            FILTER_UNITS,
            FILTER_CATEGORIES,
            FILTER_SCENES,
            RECENT_SEARCHES,
            SERVICE_REMINDER,
            ABORT_TASK,
            DELETE_DRAFT,
            MARK_UNREAD_READ,
            MARK_ALL_UNREAD_READ,
            SUBMIT_COMMENT,
        ]
        .contains(&path)
        {
            return Err(ThosError::Route);
        }
        let mut url = self.base.clone();
        url.set_path(&format!("{}{path}", self.base.path()));
        Ok(url)
    }

    pub(crate) async fn counts(&self) -> Result<ThosCounts, ThosError> {
        parse_counts(&self.read(COUNTS, json!({})).await?)
    }

    /// Reads one course result through the service hall's shared preset query.
    ///
    /// `student_id` is the bound account's own login id, derived by the
    /// Runtime from the proven identity.  It is a parameter here rather than a
    /// caller argument so the student id can never reach a caller, a DTO, or a
    /// log line: it only ever exists inside the request body this method
    /// builds.  The course number is the caller's, and it is validated before
    /// the body is built.
    pub(crate) async fn course_score(
        &self,
        course_id: &str,
        student_id: &str,
    ) -> Result<CourseScore, ThosError> {
        use crate::course_score::{parse_course_score, student_id_for_request};
        let course_id = course_id_for_request(course_id)?;
        let student_id =
            student_id_for_request(student_id).map_err(ThosError::from_course_score)?;
        let body = json!({
            "presetKey": COURSE_SCORE_PRESET_KEY,
            "param": {"XH": student_id, "KCH": course_id},
        });
        parse_course_score(&self.read(SELECT_ONE, body).await?)
            .map_err(ThosError::from_course_score)
    }

    async fn read(&self, path: &str, params: Value) -> Result<Value, ThosError> {
        let body = self.read_text(path, params).await?;
        parse_body(&body)
    }

    async fn read_text(&self, path: &str, params: Value) -> Result<String, ThosError> {
        let url = self.endpoint(path)?;
        let request = self
            .transport
            .client()
            .post(url.clone())
            .header("Content-Type", "application/json;charset=utf-8")
            .body(params.to_string())
            .build()
            .map_err(|_| ThosError::Route)?;
        // Read APIs must not replay their POST at a redirected endpoint.
        // execute_once still enters CampusHttpTransport's shared request gate.
        let response = self
            .transport
            .execute_once(self.transport.client(), request)
            .await
            .map_err(|_| ThosError::Network)?;
        let status = response.status();
        if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            return Err(ThosError::Session);
        }
        if let Some(location) = response.headers().get(LOCATION) {
            let target = location
                .to_str()
                .ok()
                .and_then(|s| url.join(s).ok())
                .ok_or(ThosError::Route)?;
            let target_class = classify_read_redirect(&target, &self.base);
            // Only a fixed classification enters the redacted log. Never
            // emit Location, including its possible ticket or query values.
            tracing::warn!(target: "thukit::security", event = "thos_read_redirect",
                thos_target = target_class, http_status = status.as_u16());
            return Err(
                if status.is_redirection()
                    && matches!(
                        target_class,
                        "identity_login"
                            | "webvpn_home"
                            | "webvpn_login"
                            | "webvpn_identity_login"
                            | "mapped_thos"
                            | "direct_thos"
                    )
                {
                    // A redirect from a read API is an unproved target session.
                    // Do not follow or replay the POST at Location. The runtime
                    // may perform its one bounded, pinned THOS handoff instead.
                    ThosError::Session
                } else {
                    ThosError::Route
                },
            );
        }
        if response.url() != &url {
            return Err(ThosError::Route);
        }
        if !status.is_success() {
            return Err(ThosError::Http);
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_BODY as u64)
        {
            return Err(ThosError::Response);
        }
        let mut response = response;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| ThosError::Network)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_BODY {
                return Err(ThosError::Response);
            }
            bytes.extend_from_slice(&chunk);
        }
        let body = std::str::from_utf8(&bytes).map_err(|_| ThosError::Response)?;
        let trimmed = body.trim();
        if trimmed.starts_with('<') || trimmed.contains("loginForm") {
            return Err(ThosError::Session);
        }
        Ok(body.to_owned())
    }

    async fn pages(&self, todo: bool) -> Result<PageSet, ThosError> {
        let mut tasks: Vec<Task> = Vec::new();
        let mut positions = HashMap::<String, usize>::new();
        let mut first_total = None;
        let mut total = 0;
        let mut stable = true;
        for page in 1..=MAX_PAGES {
            let value = self
                .read(if todo { TODO } else { ACTIVE }, page_params(todo, page))
                .await?;
            let (rows, count) = parse_page(&value, page)?;
            total = count;
            if let Some(first) = first_total {
                stable &= first == total;
            } else {
                first_total = Some(total);
            }
            let previous = tasks.len();
            for value in rows {
                let task = parse_task(value, todo)?;
                if let Some(index) = positions.get(&task.key).copied() {
                    // Conflicting snapshots must never choose one arbitrarily.
                    if tasks[index] != task {
                        return Err(ThosError::Response);
                    }
                } else {
                    positions.insert(task.key.clone(), tasks.len());
                    tasks.push(task);
                }
            }
            if tasks.len() >= total as usize {
                let complete = stable && tasks.len() == total as usize;
                return Ok(PageSet {
                    tasks,
                    total,
                    complete,
                });
            }
            if tasks.len() == previous {
                break;
            }
        }
        Ok(PageSet {
            tasks,
            total,
            complete: false,
        })
    }

    pub(crate) async fn pending(&self, counts: ThosCounts) -> Result<PendingTasks, ThosError> {
        // Both sets are needed: returned applications may not be in getDBSXList.
        let todo = self.pages(true).await?;
        let active = self.pages(false).await?;
        let complete = todo.complete && active.complete && todo.total == counts.todo;
        let processes: HashSet<_> = todo.tasks.iter().map(|t| t.process.clone()).collect();
        let mut items: Vec<_> = todo
            .tasks
            .into_iter()
            .map(|task| task.dto)
            .map(service_hall_task)
            .collect();
        items.extend(
            active
                .tasks
                .into_iter()
                .filter(|t| t.actionable && !processes.contains(&t.process))
                .map(|task| task.dto)
                .map(service_hall_task),
        );
        let coverage = if complete {
            ReadCoverage::Complete
        } else {
            ReadCoverage::Partial(IncompleteReason::CompletionUnconfirmed)
        };
        Ok(PendingTasks::from_verified(items, counts.todo, coverage))
    }

    pub(crate) async fn services(&self) -> Result<ThosServicesDto, ThosError> {
        self.services_filtered(&ThosServiceFilter::default()).await
    }

    pub(crate) async fn services_filtered(
        &self,
        filter: &ThosServiceFilter,
    ) -> Result<ThosServicesDto, ThosError> {
        filter.validate()?;
        let mut items = Vec::<ThosServiceDto>::new();
        let mut positions = HashMap::<String, usize>::new();
        let mut first_total = None;
        let mut total = 0;
        let mut stable = true;
        let mut complete = false;
        for page in 1..=MAX_PAGES {
            let params = build_services_page_params_internal(page, filter)?;
            let value = self.read(SERVICES, params).await?;
            let (rows, count) = parse_page_with_limit(&value, page, 100)?;
            total = count;
            if let Some(first) = first_total {
                stable &= first == count;
            } else {
                first_total = Some(count);
            }
            let previous = items.len();
            for value in rows {
                let item = parse_service(value)?;
                if let Some(index) = positions.get(&item.id).copied() {
                    if items[index] != item {
                        return Err(ThosError::Response);
                    }
                } else {
                    positions.insert(item.id.clone(), items.len());
                    items.push(item);
                }
            }
            if items.len() >= total as usize {
                complete = stable && items.len() == total as usize;
                break;
            }
            if items.len() == previous {
                break;
            }
        }
        let raw = service_result(items, total, complete);
        if filter.has_client_filter() {
            filter_thos_services(&raw, filter).map_err(|_| ThosError::InvalidInput)
        } else {
            Ok(raw)
        }
    }

    pub(crate) async fn task_list(&self, kind: ThosListKind) -> Result<ThosTaskListDto, ThosError> {
        self.task_list_with_selectors(kind)
            .await
            .map(|result| result.dto)
    }

    pub(crate) async fn task_list_with_selectors(
        &self,
        kind: ThosListKind,
    ) -> Result<TaskListRead, ThosError> {
        let mut items = Vec::<Task>::new();
        let mut positions = HashMap::<String, usize>::new();
        let mut first_total = None;
        let mut total = 0;
        let mut stable = true;
        for page in 1..=MAX_PAGES {
            let value = self
                .read(kind.endpoint(), list_page_params(kind, page))
                .await?;
            let (rows, count) = parse_page_with_limit(&value, page, kind.page_size())?;
            total = count;
            if let Some(first) = first_total {
                stable &= first == count;
            } else {
                first_total = Some(count);
            }
            let previous = items.len();
            for value in rows {
                let item = parse_list_task(value, kind)?;
                if let Some(index) = positions.get(&item.key).copied() {
                    if items[index] != item {
                        return Err(ThosError::Response);
                    }
                } else {
                    positions.insert(item.key.clone(), items.len());
                    items.push(item);
                }
            }
            if items.len() >= total as usize {
                let complete = stable && items.len() == total as usize;
                return Ok(task_list_read(kind, items, total, complete));
            }
            if items.len() == previous {
                break;
            }
        }
        Ok(task_list_read(kind, items, total, false))
    }

    pub(crate) async fn phase_steps(
        &self,
        aggregate_id: &str,
    ) -> Result<Vec<ThosPhaseStepDto>, ThosError> {
        if aggregate_id.is_empty()
            || aggregate_id.len() > 512
            || aggregate_id.chars().any(char::is_control)
        {
            return Err(ThosError::Route);
        }
        let value = self
            .read(PHASE_STEPS, json!({ "agg_proc_id": aggregate_id }))
            .await?;
        parse_phase_steps(&value)
    }

    pub(crate) async fn task_history(
        &self,
        proc_inst_id: &str,
    ) -> Result<ThosTaskHistoryDto, ThosError> {
        let proc_inst_id = validate_thos_id(proc_inst_id)?;
        let value = self
            .read(TASK_HISTORY, json!({ "procinst_id": proc_inst_id }))
            .await?;
        parse_task_history(proc_inst_id, &value)
    }

    pub(crate) async fn collected_services(&self) -> Result<ThosCollectedServicesDto, ThosError> {
        let value = self
            .read(
                COLLECTED_SERVICES,
                json!({ "pageNum": 1, "pageSize": 200 }),
            )
            .await?;
        parse_collected_services(&value)
    }

    pub(crate) async fn filter_metadata(&self) -> Result<ThosFilterMetadataDto, ThosError> {
        let units_val = self.read(FILTER_UNITS, json!({})).await?;
        let categories_val = self.read(FILTER_CATEGORIES, json!({})).await?;
        let scenes_val = self.read(FILTER_SCENES, json!({})).await?;
        let recent_val = self
            .read(RECENT_SEARCHES, json!({}))
            .await
            .unwrap_or(Value::Array(vec![]));
        parse_filter_metadata(&units_val, &categories_val, &scenes_val, &recent_val)
    }

    pub(crate) async fn service_reminder(
        &self,
        service_id: &str,
    ) -> Result<ThosServiceReminderDto, ThosError> {
        let service_id = validate_thos_id(service_id)?;
        let value = self
            .read(SERVICE_REMINDER, json!({ "id": service_id }))
            .await?;
        parse_service_reminder(service_id, &value)
    }

    pub(crate) async fn set_service_collected(
        &self,
        service_id: &str,
        collected: bool,
    ) -> Result<(), ThosError> {
        let service_id = validate_thos_id(service_id)?;
        let path = if collected {
            COLLECT_SERVICE
        } else {
            DECOLLECT_SERVICE
        };
        let raw = self
            .read_text(path, json!({ "service_id": service_id }))
            .await?;
        check_write_ack(&raw)
    }

    pub(crate) async fn abort_task(&self, proc_inst_id: &str) -> Result<(), ThosError> {
        let proc_inst_id = validate_thos_id(proc_inst_id)?;
        let raw = self
            .read_text(ABORT_TASK, json!({ "procinst_id": proc_inst_id }))
            .await?;
        check_write_ack(&raw)
    }

    pub(crate) async fn delete_draft(&self, proc_inst_id: &str) -> Result<(), ThosError> {
        let proc_inst_id = validate_thos_id(proc_inst_id)?;
        let raw = self
            .read_text(DELETE_DRAFT, json!({ "fk_id": proc_inst_id }))
            .await?;
        check_write_ack(&raw)
    }

    pub(crate) async fn mark_unread_read(
        &self,
        proc_inst_id: &str,
        workitem_id: &str,
    ) -> Result<(), ThosError> {
        let proc_inst_id = validate_thos_id(proc_inst_id)?;
        let workitem_id = validate_thos_id(workitem_id)?;
        let raw = self
            .read_text(
                MARK_UNREAD_READ,
                json!({
                    "proc_inst_id": proc_inst_id,
                    "workitem_ins_id": workitem_id,
                    "send_type": 0
                }),
            )
            .await?;
        check_write_ack(&raw)
    }

    pub(crate) async fn mark_all_unread_read(&self) -> Result<(), ThosError> {
        let raw = self.read_text(MARK_ALL_UNREAD_READ, json!({})).await?;
        check_write_ack(&raw)
    }

    pub(crate) async fn submit_service_comment(
        &self,
        service_id: &str,
        proc_inst_id: &str,
        score: u32,
        content: &str,
    ) -> Result<(), ThosError> {
        let service_id = validate_thos_id(service_id)?;
        let proc_inst_id = validate_thos_id(proc_inst_id)?;
        if !(1..=5).contains(&score) {
            return Err(ThosError::InvalidInput);
        }
        let content = content.trim();
        if content.len() > 2000
            || content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(ThosError::InvalidInput);
        }
        if score <= 3 && content.is_empty() {
            return Err(ThosError::InvalidInput);
        }
        let raw = self
            .read_text(
                SUBMIT_COMMENT,
                json!({
                    "service_id": service_id,
                    "task_id": proc_inst_id,
                    "score": score,
                    "content": content,
                }),
            )
            .await?;
        check_write_ack(&raw)
    }
}

fn task_list_read(
    kind: ThosListKind,
    items: Vec<Task>,
    total: u32,
    complete: bool,
) -> TaskListRead {
    let phase_selectors = if kind == ThosListKind::Phases && complete {
        items
            .iter()
            .map(|item| (item.dto.id.clone(), item.process.clone()))
            .collect()
    } else {
        HashMap::new()
    };
    TaskListRead {
        dto: task_list_result(kind, items, total, complete),
        phase_selectors,
    }
}

fn task_list_result(
    kind: ThosListKind,
    items: Vec<Task>,
    total: u32,
    complete: bool,
) -> ThosTaskListDto {
    ThosTaskListDto {
        kind: kind.key().into(),
        items: items.into_iter().map(|item| item.dto).collect(),
        reported_total: total,
        complete,
        generated_at: chrono::Utc::now().to_rfc3339(),
        source: "live".into(),
        status: if complete { "ready" } else { "partial" }.into(),
        error: (!complete).then(|| "在线服务事项尚未完整读取或查询期间发生变化，请刷新核对".into()),
    }
}

fn service_result(items: Vec<ThosServiceDto>, total: u32, complete: bool) -> ThosServicesDto {
    ThosServicesDto {
        items,
        reported_total: total,
        complete,
        generated_at: chrono::Utc::now().to_rfc3339(),
        source: "live".into(),
        status: if complete { "ready" } else { "partial" }.into(),
        error: (!complete).then(|| "在线服务目录尚未完整读取或查询期间发生变化，请刷新核对".into()),
    }
}

fn known_login_target(url: &Url, base: &Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let path = url.path().to_ascii_lowercase();
    (url.scheme() == "https"
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some("id.tsinghua.edu.cn" | "oauth.tsinghua.edu.cn")
        )
        && (path.starts_with("/do/off/ui/auth/") || path.starts_with("/oauth2/")))
        || (crate::webvpn_url::same_origin(base, url)
            && (path == "/login"
                || path == "/login/"
                || path == format!("{}/fp/login", base.path())))
}

fn classify_read_redirect(target: &Url, base: &Url) -> &'static str {
    let mut target = target.clone();
    let mapped_home = format!("/https/{MAPPING}/fp/view");
    if target.fragment() == Some("act=fp/formHome")
        && target.query() == Some("m=fp")
        && (target.path() == "/fp/view" || target.path() == mapped_home)
    {
        target.set_fragment(None);
    }
    if target.fragment().is_some() || !target.username().is_empty() || target.password().is_some() {
        return "unsafe_url";
    }
    if known_login_target(&target, base) {
        return "identity_login";
    }
    let path = target.path();
    if path.contains(['%', '\\']) {
        return "unsafe_url";
    }
    if crate::webvpn_url::same_origin(base, &target) {
        if path == "/" {
            // A mapped WebVPN resource may bounce to the gateway entry when
            // its target cookie is absent. Only the pinned handoff may run.
            return "webvpn_home";
        }
        if matches!(
            path,
            "/f/login" | "/wengine-vpn/login" | "/wengine-vpn/cookie"
        ) {
            return "webvpn_login";
        }
        if crate::portal_resume::mapped_identity_login_path(&target) {
            return "webvpn_identity_login";
        }
        if crate::portal_resume::mapped_identity_dynamic_login_form_path(&target) {
            return "webvpn_identity_login";
        }
        if crate::portal_resume::inside_identity_webvpn_mapping(&target) {
            return "webvpn_identity_mapping_other";
        }
        let prefix = format!("/https/{MAPPING}/fp/");
        if path.starts_with(&prefix)
            && crate::webvpn_url::redirect_path_stays_in_mapping(&target, "https", MAPPING)
        {
            return "mapped_thos";
        }
        let thos_root = format!("/https/{MAPPING}");
        if path == thos_root || path == format!("{thos_root}/") {
            return "webvpn_thos_root";
        }
        if path.starts_with(&format!("{thos_root}/")) {
            return "webvpn_thos_other";
        }
        if path.starts_with("/https/") {
            let Some((_, route)) = path.trim_start_matches("/https/").split_once('/') else {
                return "webvpn_other_mapping_root";
            };
            if route.is_empty() {
                return "webvpn_other_mapping_root";
            }
            if route.starts_with("fp/") {
                return "webvpn_other_mapping_fp";
            }
            if route.starts_with("do/off/ui/auth/") {
                return "webvpn_other_mapping_identity";
            }
            if route.starts_with("b/yyfw/") || route.starts_with("b/info/") {
                return "webvpn_other_mapping_info";
            }
            return "webvpn_other_mapping_route";
        }
        if path.starts_with("/http/") || path.starts_with("/http-") {
            return "webvpn_other_protocol";
        }
        return "webvpn_other_route";
    }
    if target.scheme() == "https"
        && target.host_str() == Some("thos.tsinghua.edu.cn")
        && target.port().is_none()
    {
        if path.starts_with("/fp/") {
            return "direct_thos";
        }
        return "direct_thos_other";
    }
    "foreign_origin"
}

/// The only extra navigation allowed for this selector is the THOS /fp/
/// application. Validate every hop before dispatch, and never submit a form.
pub(crate) async fn follow_handoff(
    transport: &CampusHttpTransport,
    webvpn: &Url,
    target: &str,
) -> Result<Url, ThosError> {
    let mut url = Url::parse(target).map_err(|_| ThosError::Route)?;
    let prefix = format!("/https/{MAPPING}/fp/");
    let mut seen = HashSet::new();
    for _ in 0..8 {
        // THU Info's THOS_HOME is /fp/view?m=fp#act=fp/formHome.
        // Its fragment is a browser route, never part of an HTTP request.
        // Accept only that known homepage route before applying the usual
        // fragment-free origin and path checks; arbitrary fragments stay errors.
        if url.fragment() == Some("act=fp/formHome")
            && url.path() == format!("{prefix}view")
            && url.query() == Some("m=fp")
        {
            url.set_fragment(None);
        }
        if !crate::webvpn_url::same_origin(webvpn, &url)
            || !url.path().starts_with(&prefix)
            // THOS handoff paths are literal ASCII application routes.
            // Encoded separators/dot segments must not escape /fp/ while
            // remaining within the broader WebVPN host mapping.
            || url.path().contains(['%', '\\'])
            || !crate::webvpn_url::redirect_path_stays_in_mapping(&url, "https", MAPPING)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !seen.insert(url.to_string())
        {
            return Err(ThosError::Route);
        }
        let request = transport
            .client()
            .get(url.clone())
            .build()
            .map_err(|_| ThosError::Route)?;
        let response = transport
            .execute_once(transport.client(), request)
            .await
            .map_err(|_| ThosError::Network)?;
        if matches!(
            response.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ) {
            return Err(ThosError::Session);
        }
        if response.status().is_redirection() {
            let target = response
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| url.join(v).ok())
                .ok_or(ThosError::Route)?;
            if known_login_target(&target, webvpn) {
                return Err(ThosError::Session);
            }
            url = target;
            continue;
        }
        if !response.status().is_success() {
            return Err(ThosError::Http);
        }
        // Navigation success alone is not service proof. The caller must
        // immediately validate allNum on this same Cookie jar and account.
        return Ok(url);
    }
    Err(ThosError::Route)
}

fn login_message(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "请先登录",
        "请重新登录",
        "未登录",
        "登录失效",
        "登录已失效",
        "会话已过期",
        "session expired",
        "login required",
        "not logged in",
        "unauthorized",
    ]
    .iter()
    .any(|s| lower.contains(s))
}

fn parse_body(body: &str) -> Result<Value, ThosError> {
    if body.trim_start().starts_with('<') {
        let lower = body.to_ascii_lowercase();
        let classified = crate::campus_html::classify_page(body);
        return Err(
            if matches!(
                classified,
                crate::campus_html::PageClass::Login | crate::campus_html::PageClass::Expired
            ) || login_message(body)
                || lower.contains("<title>登录</title>")
                || lower.contains("name=\"i_user\"")
                || lower.contains("name='i_user'")
                || lower.contains("/do/off/ui/auth/login")
            {
                ThosError::Session
            } else {
                ThosError::Response
            },
        );
    }
    let value: Value = serde_json::from_str(body).map_err(|_| ThosError::Response)?;
    if value.is_array() {
        // The pinned phase-step endpoint returns a top-level array. Object
        // readers still reject it through their own required-field checks.
        return Ok(value);
    }
    let object = value.as_object().ok_or(ThosError::Response)?;
    if ["msg", "message", "error"].iter().any(|k| {
        object
            .get(*k)
            .and_then(Value::as_str)
            .is_some_and(login_message)
    }) || ["code", "status"]
        .iter()
        .any(|k| object.get(*k).is_some_and(|v| v == 401 || v == "401"))
    {
        return Err(ThosError::Session);
    }
    if object.get("success") == Some(&Value::Bool(false))
        || object
            .get("result")
            .and_then(Value::as_str)
            .is_some_and(|s| matches!(s, "error" | "failure" | "failed"))
        || object
            .get("code")
            .is_some_and(|v| !matches!(v.as_str(), Some("0" | "200")) && v != 0 && v != 200)
    {
        return Err(ThosError::Business);
    }
    Ok(value)
}

fn number(object: &Map<String, Value>, key: &str) -> Result<u32, ThosError> {
    match object.get(key) {
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|n| n.try_into().ok())
            .ok_or(ThosError::Response),
        Some(Value::String(s))
            if !s.trim().is_empty() && s.trim().bytes().all(|b| b.is_ascii_digit()) =>
        {
            s.trim().parse().map_err(|_| ThosError::Response)
        }
        _ => Err(ThosError::Response),
    }
}

fn parse_counts(value: &Value) -> Result<ThosCounts, ThosError> {
    let object = value.as_object().ok_or(ThosError::Response)?;
    number(object, "zbNum")?;
    Ok(ThosCounts {
        todo: number(object, "AuditSvsNum")?,
    })
}

/// One course result read from the service hall's preset query.
///
/// The parser and the input validation live in [`crate::course_score`]; this
/// client only supplies the transport-verified request and body.
pub(crate) use crate::course_score::CourseScore;

/// Validates one caller-supplied course number before it can enter a body.
pub(crate) fn course_id_for_request(course_id: &str) -> Result<&str, ThosError> {
    crate::course_score::course_id_for_request(course_id).map_err(ThosError::from_course_score)
}

fn parse_page(value: &Value, page: u32) -> Result<(&Vec<Value>, u32), ThosError> {
    parse_page_with_limit(value, page, 50)
}

fn parse_page_with_limit(
    value: &Value,
    page: u32,
    limit: usize,
) -> Result<(&Vec<Value>, u32), ThosError> {
    let object = value.as_object().ok_or(ThosError::Response)?;
    if object.contains_key("pageNum") && number(object, "pageNum")? != page {
        return Err(ThosError::Response);
    }
    let rows = object
        .get("list")
        .and_then(Value::as_array)
        .ok_or(ThosError::Response)?;
    if rows.len() > limit {
        return Err(ThosError::Response);
    }
    Ok((rows, number(object, "total")?))
}

fn phase_state(raw: &str) -> &'static str {
    match raw {
        "0" => "未开始",
        "1" => "正在办理",
        "4" => "已完成",
        "5" => "办理失败",
        _ => "状态未知（服务返回）",
    }
}

fn parse_phase_steps(value: &Value) -> Result<Vec<ThosPhaseStepDto>, ThosError> {
    let rows = value.as_array().ok_or(ThosError::Response)?;
    if rows.len() > 200 {
        return Err(ThosError::Response);
    }
    let mut total_items = 0usize;
    rows.iter()
        .enumerate()
        .map(|(index, raw)| {
            let object = raw.as_object().ok_or(ThosError::Response)?;
            let name = text(object, &["ACT_NAME", "act_name"])?;
            let order = text(object, &["ACT_ORDER_ID", "act_order_id"])?;
            let order = if order.is_empty() {
                (index + 1).to_string()
            } else if order.len() <= 32 {
                order
            } else {
                return Err(ThosError::Response);
            };
            if name.is_empty() || name.len() > 512 {
                return Err(ThosError::Response);
            }
            let item_rows = object
                .get("itemInfo")
                .and_then(Value::as_array)
                .ok_or(ThosError::Response)?;
            total_items = total_items.saturating_add(item_rows.len());
            if item_rows.len() > 200 || total_items > 2000 {
                return Err(ThosError::Response);
            }
            let items = item_rows
                .iter()
                .map(|raw_item| {
                    let item = raw_item.as_object().ok_or(ThosError::Response)?;
                    let name = text(item, &["ITEM_NAME", "item_name"])?;
                    if name.is_empty() || name.len() > 512 {
                        return Err(ThosError::Response);
                    }
                    Ok(ThosPhaseStepItemDto {
                        name,
                        state: phase_state(&text(item, &["ITEM_STATE", "item_state"])?).into(),
                    })
                })
                .collect::<Result<Vec<_>, ThosError>>()?;
            Ok(ThosPhaseStepDto {
                order,
                name,
                state: phase_state(&text(object, &["ACT_STATE", "act_state"])?).into(),
                items,
            })
        })
        .collect()
}

fn parse_service(value: &Value) -> Result<ThosServiceDto, ThosError> {
    let object = value.as_object().ok_or(ThosError::Response)?;
    let id = text(object, &["ID", "SERVICE_ID"])?;
    let name = text(object, &["NAME", "SERVICE_NAME"])?;
    if id.is_empty() || name.is_empty() {
        return Err(ThosError::Response);
    }
    let kind = match text(object, &["UW_TYPE", "TYPE"])?.as_str() {
        "0" => Some("form"),
        "1" => Some("guide"),
        "2" => Some("integration"),
        "3" | "6" => Some("group"),
        _ => None,
    };
    let in_open_period = match text(object, &["IS_TIME_VALID"])?.as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    };
    Ok(ThosServiceDto {
        id,
        name,
        department: text(object, &["UNIT_NAME", "UNIT_SHORT_NAME"])?,
        kind: kind.map(str::to_owned),
        in_open_period,
    })
}

fn text(object: &Map<String, Value>, keys: &[&str]) -> Result<String, ThosError> {
    for key in keys {
        let value = match object.get(*key) {
            None | Some(Value::Null) => continue,
            Some(Value::String(s)) => s.trim().to_owned(),
            Some(Value::Number(n)) => n.to_string(),
            _ => return Err(ThosError::Response),
        };
        if value.is_empty() {
            continue;
        }
        if value.len() > 8192 || value.chars().any(char::is_control) {
            return Err(ThosError::Response);
        }
        return Ok(value);
    }
    Ok(String::new())
}

fn parse_task(value: &Value, todo: bool) -> Result<Task, ThosError> {
    let object = value.as_object().ok_or(ThosError::Response)?;
    let process = text(
        object,
        &["proc_inst_id", "procinst_id", "PROC_INST_ID", "PROCINST_ID"],
    )?;
    let title = text(object, &["service_name", "SERVICE_NAME"])?;
    if process.is_empty() || title.is_empty() {
        return Err(ThosError::Response);
    }
    let task = text(object, &["task_id", "WORKITEM_INS_ID", "TASK_ID"])?;
    // JSON tuple avoids delimiter collisions and never exposes process/task ids to Flutter.
    let key = serde_json::to_string(&(&process, if todo { task.as_str() } else { "" }))
        .map_err(|_| ThosError::Response)?;
    let returned = text(object, &["BUTSTATUS"])? == "1";
    let actionable = returned || text(object, &["APPROVE"])? == "1";
    let raw = text(object, &["SCHEDULE"])?;
    let progress = if raw.is_empty() {
        None
    } else {
        // THU Info treats absent/sentinel progress as unknown. It is optional
        // presentation metadata, not evidence that the workflow is complete.
        raw.trim_end_matches('%')
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
            .map(|n| n.floor() as u32)
    };
    let service_id = non_empty(text(object, &["service_id", "SERVICE_ID"])?);
    let workitem_id = non_empty(task);
    let summary = non_empty(text(object, &["summary", "SUMMARY"])?);
    Ok(Task {
        dto: ThosTaskDto {
            id: crate::learn_todos::stable_uuid("thos-task", &key).to_string(),
            title,
            status: if returned {
                "退回修改"
            } else if todo || actionable {
                "待我处理"
            } else {
                "正在办理"
            }
            .into(),
            node: text(object, &["CURRENT_ACT_NAME", "task_name", "ACT_NAME"])?,
            date: text(
                object,
                &["complete_time", "apply_time", "start_time", "START_TIME"],
            )?,
            progress,
            proc_inst_id: non_empty(process.clone()),
            service_id,
            workitem_id,
            star_rating: None,
            summary,
        },
        process,
        key,
        actionable,
    })
}

fn parse_list_task(value: &Value, kind: ThosListKind) -> Result<Task, ThosError> {
    let object = value.as_object().ok_or(ThosError::Response)?;
    let (process, title, status, node, date, task_id, progress) = match kind {
        ThosListKind::Completed => {
            let state = text(object, &["current_state", "CURRENT_STATE"])?;
            let status = match state.as_str() {
                "4" => "办理成功",
                "5" => "办理失败",
                "9" => "已撤回",
                _ => "已办结",
            };
            (
                text(
                    object,
                    &["proc_inst_id", "procinst_id", "PROC_INST_ID", "PROCINST_ID"],
                )?,
                text(object, &["service_name", "SERVICE_NAME"])?,
                status,
                text(object, &["CURRENT_ACT_NAME", "task_name", "ACT_NAME"])?,
                text(
                    object,
                    &["complete_time", "apply_time", "start_time", "START_TIME"],
                )?,
                String::new(),
                parse_task_progress(&text(object, &["SCHEDULE"])?)?,
            )
        }
        ThosListKind::Drafts => (
            text(object, &["processInstId", "process_inst_id", "procinst_id"])?,
            text(object, &["draftName", "service_name", "SERVICE_NAME"])?,
            "草稿",
            String::new(),
            text(object, &["modifyTime", "startTime"])?,
            String::new(),
            None,
        ),
        ThosListKind::Unread => {
            let read_state = text(object, &["READSTATE", "readState"])?;
            (
                text(object, &["procinst_id", "proc_inst_id", "PROC_INST_ID"])?,
                text(object, &["service_name", "SERVICE_NAME"])?,
                if read_state.is_empty() {
                    "未阅"
                } else {
                    "已阅"
                },
                text(object, &["curActName", "CURRENT_ACT_NAME", "task_name"])?,
                text(object, &["apply_time", "start_time", "START_TIME"])?,
                text(object, &["task_id", "WORKITEM_INS_ID", "TASK_ID"])?,
                None,
            )
        }
        ThosListKind::Phases => {
            let state = text(object, &["STATE", "state"])?;
            let current = optional_number(object, &["NUMS"])?;
            let total = optional_number(object, &["SUMTEMP"])?;
            let progress = match (current, total) {
                (Some(current), Some(total)) if total > 0 && current <= total => {
                    Some(((current as u64 * 100) / total as u64) as u32)
                }
                _ => None,
            };
            (
                text(object, &["AGG_PROC_ID", "agg_proc_id"])?,
                text(object, &["NAME", "name"])?,
                match state.as_str() {
                    "1" => "正在办理",
                    "4" => "办理成功",
                    "5" => "办理失败",
                    _ => "状态未知",
                },
                match (current, total) {
                    (Some(current), Some(total)) => format!("当前进度 {current}/{total}"),
                    _ => String::new(),
                },
                String::new(),
                String::new(),
                progress,
            )
        }
    };
    if process.is_empty() || title.is_empty() {
        return Err(ThosError::Response);
    }
    let key = serde_json::to_string(&(process.as_str(), task_id.as_str()))
        .map_err(|_| ThosError::Response)?;
    let stable_key = format!("{}:{key}", kind.key());
    let service_id = non_empty(text(object, &["service_id", "SERVICE_ID"])?);
    let workitem_id = non_empty(task_id);
    let star_rating = parse_star_rating(&text(object, &["STAR", "star"])?);
    let summary = non_empty(text(object, &["summary", "SUMMARY"])?);
    Ok(Task {
        dto: ThosTaskDto {
            id: crate::learn_todos::stable_uuid("thos-task", &stable_key).to_string(),
            title,
            status: status.into(),
            node,
            date,
            progress,
            proc_inst_id: non_empty(process.clone()),
            service_id,
            workitem_id,
            star_rating,
            summary,
        },
        process,
        key,
        actionable: false,
    })
}

fn optional_number(object: &Map<String, Value>, keys: &[&str]) -> Result<Option<u32>, ThosError> {
    let raw = text(object, keys)?;
    if raw.is_empty() {
        Ok(None)
    } else if raw.bytes().all(|b| b.is_ascii_digit()) {
        raw.parse::<u32>()
            .map(Some)
            .map_err(|_| ThosError::Response)
    } else {
        Err(ThosError::Response)
    }
}

fn parse_task_progress(raw: &str) -> Result<Option<u32>, ThosError> {
    if raw.is_empty() {
        return Ok(None);
    }
    let raw = raw.strip_suffix('%').unwrap_or(raw);
    match raw.parse::<f64>() {
        Ok(value) if value.is_finite() && (0.0..=100.0).contains(&value) => {
            Ok(Some(value.floor() as u32))
        }
        _ => Ok(None), // Upstream progress is optional presentation metadata.
    }
}

fn list_page_params(kind: ThosListKind, page: u32) -> Value {
    let mut params = json!({
        "pageNum": if kind == ThosListKind::Completed { json!(page) } else { json!(page.to_string()) },
        "pageSize": if kind == ThosListKind::Completed { json!(50) } else { json!("10") },
    });
    let fields: &[&str] = match kind {
        ThosListKind::Completed => &[
            "serviceName",
            "startTime",
            "endTime",
            "assess",
            "result",
            "completestart_time",
            "completeend_time",
            "procinst_id",
            "summary",
        ],
        ThosListKind::Drafts => &["draftName", "processInstId", "draftSummary"],
        ThosListKind::Unread => &[
            "service_name",
            "start_date",
            "end_date",
            "apply_name",
            "unit_name",
            "procinst_id",
            "summary",
            "readresult",
            "bjstart_date",
            "bjend_date",
            "result",
        ],
        ThosListKind::Phases => &["name", "agg_proc_id", "state"],
    };
    let object = params.as_object_mut().expect("fixed object");
    for field in fields {
        object.insert((*field).into(), Value::String(String::new()));
    }
    params
}

fn page_params(todo: bool, page: u32) -> Value {
    let mut params = json!({ "pageNum": page, "pageSize": 50 });
    let object = params.as_object_mut().expect("fixed object");
    let fields: &[&str] = if todo {
        &[
            "service_name",
            "job_number",
            "unit_name",
            "procinst_id",
            "currentNode",
            "summary",
            "start_date",
            "end_date",
        ]
    } else {
        &[
            "serviceName",
            "startTime",
            "endTime",
            "procinst_id",
            "summary",
            "currentNode",
        ]
    };
    for field in fields {
        object.insert((*field).into(), Value::String(String::new()));
    }
    if todo {
        object.insert("status".into(), Value::String("1".into()));
    }
    params
}

/// Canonical THOS service portal origin for WebView handoff.
pub const THOS_WEBVIEW_ORIGIN: &str = "https://thos.tsinghua.edu.cn/fp/";

/// Search and category filter for THOS online service hall catalogue queries.
///
/// Server-side parameters (`category_ids`, `unit_id`, `first_character`) map
/// directly onto the existing `AllSvsByConditionpage` endpoint; client-side
/// filters (`keyword`, `department`, `kind`, `open_only`) narrow the returned
/// catalogue entries safely without inventing new endpoints.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThosServiceFilter {
    /// Case-insensitive substring query matched against service name,
    /// department, kind, or ID.
    pub keyword: Option<String>,
    /// Server-side `category_ids` parameter for `AllSvsByConditionpage`.
    pub category_ids: Option<String>,
    /// Server-side `unit_id` parameter for `AllSvsByConditionpage`.
    pub unit_id: Option<String>,
    /// Server-side `firstCharacter` filter (single ASCII letter `A`-`Z`).
    pub first_character: Option<String>,
    /// Client-side case-insensitive substring filter on department name.
    pub department: Option<String>,
    /// Client-side case-insensitive substring filter on service kind.
    pub kind: Option<String>,
    /// When true, retain only services currently in their open period.
    pub open_only: bool,
}

impl ThosServiceFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_keyword(mut self, keyword: impl Into<String>) -> Self {
        self.keyword = Some(keyword.into());
        self
    }

    pub fn with_category_ids(mut self, category_ids: impl Into<String>) -> Self {
        self.category_ids = Some(category_ids.into());
        self
    }

    pub fn with_unit_id(mut self, unit_id: impl Into<String>) -> Self {
        self.unit_id = Some(unit_id.into());
        self
    }

    pub fn with_first_character(mut self, first_character: impl Into<String>) -> Self {
        self.first_character = Some(first_character.into());
        self
    }

    pub fn with_department(mut self, department: impl Into<String>) -> Self {
        self.department = Some(department.into());
        self
    }

    pub fn with_kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    pub fn open_only(mut self, open_only: bool) -> Self {
        self.open_only = open_only;
        self
    }

    pub fn has_server_filter(&self) -> bool {
        self.category_ids
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty())
            || self
                .unit_id
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self
                .first_character
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
    }

    pub fn has_client_filter(&self) -> bool {
        self.keyword.as_deref().is_some_and(|v| !v.trim().is_empty())
            || self
                .department
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self.kind.as_deref().is_some_and(|v| !v.trim().is_empty())
            || self.open_only
    }

    pub(crate) fn validate(&self) -> Result<(), ThosError> {
        for field in [
            self.keyword.as_deref(),
            self.category_ids.as_deref(),
            self.unit_id.as_deref(),
            self.department.as_deref(),
            self.kind.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if field.chars().count() > 128 || field.chars().any(char::is_control) {
                return Err(ThosError::InvalidInput);
            }
        }
        if let Some(ch) = self.first_character.as_deref() {
            let trimmed = ch.trim();
            if !trimmed.is_empty()
                && (trimmed.len() != 1 || !trimmed.bytes().all(|b| b.is_ascii_alphabetic()))
            {
                return Err(ThosError::InvalidInput);
            }
        }
        Ok(())
    }
}

/// Builds the JSON payload for `AllSvsByConditionpage` from a page number and
/// [`ThosServiceFilter`].
pub fn build_services_page_params(
    page: u32,
    filter: &ThosServiceFilter,
) -> Result<Value, String> {
    if page == 0 || page > MAX_PAGES {
        return Err("THOS 服务目录页码超出范围".to_owned());
    }
    filter
        .validate()
        .map_err(|_| "THOS 服务筛选参数格式无效".to_owned())?;
    let category_ids = filter
        .category_ids
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    let unit_id = filter.unit_id.as_deref().map(str::trim).unwrap_or_default();
    let first_character = filter
        .first_character
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or_default();
    Ok(json!({
        "pageNum": page,
        "pageSize": 100,
        "project_id": "",
        "category_ids": category_ids,
        "firstCharacter": first_character,
        "unit_id": unit_id,
        "orderBy": "defaultAsc",
        "isCollect": "all",
        "isRecommend": "no"
    }))
}

fn build_services_page_params_internal(
    page: u32,
    filter: &ThosServiceFilter,
) -> Result<Value, ThosError> {
    build_services_page_params(page, filter).map_err(|_| ThosError::InvalidInput)
}

/// Filters a [`ThosServicesDto`] snapshot locally using the client-side
/// predicates in [`ThosServiceFilter`].
pub fn filter_thos_services(
    services: &ThosServicesDto,
    filter: &ThosServiceFilter,
) -> Result<ThosServicesDto, String> {
    filter
        .validate()
        .map_err(|_| "THOS 服务筛选参数格式无效".to_owned())?;
    let keyword = filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let department = filter
        .department
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let kind = filter
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let items: Vec<ThosServiceDto> = services
        .items
        .iter()
        .filter(|item| {
            if filter.open_only && item.in_open_period != Some(true) {
                return false;
            }
            if let Some(dept_needle) = department.as_deref() {
                if !item.department.to_lowercase().contains(dept_needle) {
                    return false;
                }
            }
            if let Some(kind_needle) = kind.as_deref() {
                let matches_kind = item
                    .kind
                    .as_deref()
                    .is_some_and(|k| k.to_lowercase().contains(kind_needle));
                if !matches_kind {
                    return false;
                }
            }
            if let Some(kw) = keyword.as_deref() {
                let in_name = item.name.to_lowercase().contains(kw);
                let in_dept = item.department.to_lowercase().contains(kw);
                let in_id = item.id.to_lowercase().contains(kw);
                let in_kind = item
                    .kind
                    .as_deref()
                    .is_some_and(|k| k.to_lowercase().contains(kw));
                if !(in_name || in_dept || in_id || in_kind) {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect();

    Ok(ThosServicesDto {
        reported_total: items.len() as u32,
        items,
        complete: services.complete,
        generated_at: services.generated_at.clone(),
        source: services.source.clone(),
        status: services.status.clone(),
        error: services.error.clone(),
    })
}

/// Builds the canonical WebView entry URL for opening a THOS online service by
/// its service ID (`https://thos.tsinghua.edu.cn/fp/view?m=fp#from=hall&serveID=<id>`).
pub fn thos_service_webview_url(service_id: &str) -> Result<Url, String> {
    let trimmed = service_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.chars().any(|c| {
            c.is_control() || c.is_whitespace() || matches!(c, '/' | '?' | '#' | '&' | '=' | ':')
        })
    {
        return Err("THOS 服务标识格式无效".to_owned());
    }
    Url::parse(&format!(
        "https://thos.tsinghua.edu.cn/fp/view?m=fp#from=hall&serveID={trimmed}"
    ))
    .map_err(|_| "THOS 服务链接构造失败".to_owned())
}


fn non_empty(value: String) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

fn parse_star_rating(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<u32>().ok().filter(|&n| (1..=5).contains(&n))
}

fn validate_thos_id(raw: &str) -> Result<&str, ThosError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || trimmed.chars().any(char::is_control) {
        return Err(ThosError::InvalidInput);
    }
    Ok(trimmed)
}

fn check_write_ack(raw: &str) -> Result<(), ThosError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "true" | "success" | "ok" | "\"success\"" | "\"true\"" | "1"
    ) {
        return Ok(());
    }
    if matches!(lower.as_str(), "false" | "fail" | "error" | "\"false\"") {
        return Err(ThosError::Business);
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if let Some(b) = value.as_bool() {
            return if b { Ok(()) } else { Err(ThosError::Business) };
        }
        if let Some(obj) = value.as_object() {
            if let Some(res) = obj.get("result").and_then(Value::as_bool) {
                if !res {
                    return Err(ThosError::Business);
                }
            }
            if let Some(status) = obj.get("errorStatus").and_then(Value::as_str) {
                if status != "0" && !status.is_empty() {
                    return Err(ThosError::Business);
                }
            }
            if let Some(code) = obj.get("code").and_then(Value::as_i64) {
                if code != 0 && code != 200 {
                    return Err(ThosError::Business);
                }
            }
            if let Some(ok) = obj.get("success").and_then(Value::as_bool) {
                if !ok {
                    return Err(ThosError::Business);
                }
            }
            return Ok(());
        }
    }
    Ok(())
}

fn loose_text(object: &Map<String, Value>, keys: &[&str]) -> String {
    for key in keys {
        match object.get(*key) {
            Some(Value::String(s)) => {
                let t = s.trim();
                if !t.is_empty() {
                    return t.to_owned();
                }
            }
            Some(Value::Number(n)) => return n.to_string(),
            Some(Value::Bool(b)) => return b.to_string(),
            _ => {}
        }
    }
    String::new()
}

pub(crate) fn parse_task_history(
    proc_inst_id: &str,
    value: &Value,
) -> Result<ThosTaskHistoryDto, ThosError> {
    let rows = if let Some(arr) = value.as_array() {
        arr.as_slice()
    } else if let Some(arr) = value
        .as_object()
        .and_then(|o| o.get("rows").or_else(|| o.get("list")).or_else(|| o.get("data")))
        .and_then(Value::as_array)
    {
        arr.as_slice()
    } else {
        return Err(ThosError::Response);
    };
    let mut items = Vec::with_capacity(rows.len());
    for raw in rows {
        let obj = raw.as_object().ok_or(ThosError::Response)?;
        let node_name = loose_text(
            obj,
            &["approve_name", "approving_name", "actName", "ACT_NAME"],
        );
        let approver = loose_text(obj, &["approve_person", "APPROVE_PERSON", "assignee"]);
        let time = loose_text(obj, &["approve_date_hm", "approve_date", "approve_date_easy"]);
        let opinion = loose_text(obj, &["approve_opinion", "APPROVE_OPINION"]);
        let result = loose_text(obj, &["approve_result", "APPROVE_RESULT"]);
        let state = loose_text(obj, &["current_state", "CURRENT_STATE"]);
        let task_id = loose_text(obj, &["task_id", "TASK_ID"]);
        let has_attachment = match obj.get("isuploadFile") {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => s.trim() == "1" || s.trim().eq_ignore_ascii_case("true"),
            Some(Value::Number(n)) => n.as_i64() == Some(1),
            _ => false,
        };
        items.push(ThosHistoryEntryDto {
            node_name,
            approver,
            time,
            opinion,
            result,
            state,
            task_id,
            has_attachment,
        });
    }
    Ok(ThosTaskHistoryDto {
        proc_inst_id: proc_inst_id.to_owned(),
        items,
    })
}

pub(crate) fn parse_collected_services(value: &Value) -> Result<ThosCollectedServicesDto, ThosError> {
    let rows = if let Some(arr) = value.as_array() {
        arr.as_slice()
    } else if let Some(arr) = value
        .as_object()
        .and_then(|o| o.get("rows").or_else(|| o.get("list")).or_else(|| o.get("data")))
        .and_then(Value::as_array)
    {
        arr.as_slice()
    } else {
        return Err(ThosError::Response);
    };
    let mut items = Vec::with_capacity(rows.len());
    for raw in rows {
        let obj = raw.as_object().ok_or(ThosError::Response)?;
        let id = loose_text(obj, &["ID", "SERVICE_ID", "service_id", "id"]);
        let name = loose_text(obj, &["NAME", "SERVICE_NAME", "service_name", "name"]);
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let department = loose_text(obj, &["UNIT_NAME", "UNIT_SHORT_NAME", "unit_name"]);
        let kind = match loose_text(obj, &["UW_TYPE", "TYPE", "type"]).as_str() {
            "0" => Some("form".to_owned()),
            "1" => Some("guide".to_owned()),
            "2" => Some("integration".to_owned()),
            "3" | "6" => Some("group".to_owned()),
            _ => None,
        };
        let in_open_period = match loose_text(obj, &["IS_TIME_VALID", "is_time_valid"]).as_str() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        };
        items.push(ThosCollectedServiceItemDto {
            id,
            name,
            department,
            kind,
            in_open_period,
        });
    }
    Ok(ThosCollectedServicesDto { items })
}

pub(crate) fn parse_filter_metadata(
    units_val: &Value,
    categories_val: &Value,
    scenes_val: &Value,
    recent_val: &Value,
) -> Result<ThosFilterMetadataDto, ThosError> {
    fn extract_arr(v: &Value) -> &[Value] {
        v.as_array()
            .map(Vec::as_slice)
            .or_else(|| {
                v.as_object()
                    .and_then(|o| o.get("rows").or_else(|| o.get("list")).or_else(|| o.get("data")))
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
            })
            .unwrap_or(&[])
    }

    let mut units = Vec::new();
    for raw in extract_arr(units_val) {
        if let Some(obj) = raw.as_object() {
            let id = loose_text(obj, &["UNIT_ID", "unit_id", "id"]);
            let name = loose_text(obj, &["UNIT_NAME", "unit_name", "name"]);
            if !id.is_empty() && !name.is_empty() {
                units.push(ThosFilterOptionDto { id, name });
            }
        }
    }

    let mut categories = Vec::new();
    for raw in extract_arr(categories_val) {
        if let Some(obj) = raw.as_object() {
            let id = loose_text(obj, &["CATEGORY_ID", "category_id", "id"]);
            let name = loose_text(obj, &["CATEGORY_NAME", "category_name", "name"]);
            if !id.is_empty() && !name.is_empty() {
                categories.push(ThosFilterOptionDto { id, name });
            }
        }
    }

    let mut scenes = Vec::new();
    for raw in extract_arr(scenes_val) {
        if let Some(obj) = raw.as_object() {
            let id = loose_text(obj, &["RESOURCE_ID", "resource_id", "id"]);
            let name = loose_text(obj, &["NAME", "name"]);
            let category_id = loose_text(obj, &["CATEGORY_ID", "category_id"]);
            let category_name = loose_text(obj, &["CATEGORY_NAME", "category_name"]);
            if !id.is_empty() && !name.is_empty() {
                scenes.push(ThosFilterSceneDto {
                    id,
                    name,
                    category_id,
                    category_name,
                });
            }
        }
    }

    let mut recent_searches = Vec::new();
    for raw in extract_arr(recent_val) {
        if let Some(s) = raw.as_str() {
            let t = s.trim();
            if !t.is_empty() {
                recent_searches.push(t.to_owned());
            }
        } else if let Some(obj) = raw.as_object() {
            let term = loose_text(obj, &["SERVICE_NAME", "serviceName", "SEARCH_TERM", "name"]);
            if !term.is_empty() {
                recent_searches.push(term);
            }
        }
    }

    Ok(ThosFilterMetadataDto {
        units,
        categories,
        scenes,
        recent_searches,
    })
}

pub(crate) fn parse_service_reminder(
    service_id: &str,
    value: &Value,
) -> Result<ThosServiceReminderDto, ThosError> {
    let obj = value.as_object().ok_or(ThosError::Response)?;
    let title = loose_text(obj, &["REMINDER_TITLE", "reminder_title", "title"]);
    let content = loose_text(obj, &["reminder", "REMINDER", "content"]);
    let status = loose_text(obj, &["REMINDER_STATUS", "reminder_status", "status"]);
    let enabled = status == "1"
        || status.eq_ignore_ascii_case("true")
        || (!content.is_empty() && status != "0");
    Ok(ThosServiceReminderDto {
        service_id: service_id.to_owned(),
        title,
        content,
        enabled,
    })
}

#[cfg(test)]
mod thos_filter_and_webview_tests {
    use super::*;

    fn sample_services() -> ThosServicesDto {
        ThosServicesDto {
            items: vec![
                ThosServiceDto {
                    id: "srv-001".into(),
                    name: "在读证明申请".into(),
                    department: "教务处".into(),
                    kind: Some("证明类".into()),
                    in_open_period: Some(true),
                },
                ThosServiceDto {
                    id: "srv-002".into(),
                    name: "宿舍调换申请".into(),
                    department: "学生社区管理服务中心".into(),
                    kind: Some("住宿类".into()),
                    in_open_period: Some(false),
                },
                ThosServiceDto {
                    id: "srv-003".into(),
                    name: "成绩单英文翻译".into(),
                    department: "教务处".into(),
                    kind: Some("证明类".into()),
                    in_open_period: Some(true),
                },
            ],
            reported_total: 3,
            complete: true,
            generated_at: "2026-12-13T00:00:00Z".into(),
            source: "live".into(),
            status: "ready".into(),
            error: None,
        }
    }

    #[test]
    fn build_services_page_params_populates_server_filters_and_normalizes_letter() {
        let filter = ThosServiceFilter::new()
            .with_category_ids("cat-1,cat-2")
            .with_unit_id("unit-42")
            .with_first_character("c");
        let params = build_services_page_params(1, &filter).unwrap();
        assert_eq!(params["pageNum"], 1);
        assert_eq!(params["pageSize"], 100);
        assert_eq!(params["category_ids"], "cat-1,cat-2");
        assert_eq!(params["unit_id"], "unit-42");
        assert_eq!(params["firstCharacter"], "C");
    }

    #[test]
    fn build_services_page_params_rejects_invalid_inputs() {
        assert!(build_services_page_params(0, &ThosServiceFilter::default()).is_err());
        assert!(build_services_page_params(
            1,
            &ThosServiceFilter::new().with_first_character("AB")
        )
        .is_err());
        assert!(build_services_page_params(
            1,
            &ThosServiceFilter::new().with_category_ids("bad
cat")
        )
        .is_err());
    }

    #[test]
    fn filter_thos_services_matches_keyword_department_kind_and_open_only() {
        let all = sample_services();

        let by_kw = filter_thos_services(&all, &ThosServiceFilter::new().with_keyword("成绩")).unwrap();
        assert_eq!(by_kw.items.len(), 1);
        assert_eq!(by_kw.items[0].id, "srv-003");
        assert_eq!(by_kw.reported_total, 1);

        let by_dept = filter_thos_services(
            &all,
            &ThosServiceFilter::new()
                .with_department("教务处")
                .with_kind("证明")
                .open_only(true),
        )
        .unwrap();
        assert_eq!(by_dept.items.len(), 2);

        let closed_excluded = filter_thos_services(
            &all,
            &ThosServiceFilter::new()
                .with_keyword("宿舍")
                .open_only(true),
        )
        .unwrap();
        assert!(closed_excluded.items.is_empty());
    }

    #[test]
    fn thos_service_webview_url_builds_canonical_url_and_passes_validation() {
        let url = thos_service_webview_url("srv-001").unwrap();
        assert_eq!(
            url.as_str(),
            "https://thos.tsinghua.edu.cn/fp/view?m=fp#from=hall&serveID=srv-001"
        );
        crate::webview_session::validate_webview_target_url(url.as_str())
            .expect("THOS service URL must pass WebView validation");

        assert!(thos_service_webview_url("").is_err());
        assert!(thos_service_webview_url("bad&id=1").is_err());
        assert!(thos_service_webview_url("../evil").is_err());
    }

    #[test]
    fn parses_task_history_and_write_acks() {
        let hist = parse_task_history(
            "proc-1",
            &json!([
                {
                    "approve_name": "院系审核",
                    "approve_person": "张老师",
                    "approve_date_hm": "2026-09-01 10:00",
                    "approve_opinion": "同意",
                    "approve_result": "通过",
                    "current_state": "4",
                    "task_id": "t-1",
                    "isuploadFile": "1"
                }
            ]),
        )
        .unwrap();
        assert_eq!(hist.proc_inst_id, "proc-1");
        assert_eq!(hist.items.len(), 1);
        assert_eq!(hist.items[0].node_name, "院系审核");
        assert!(hist.items[0].has_attachment);

        assert!(check_write_ack("success").is_ok());
        assert!(check_write_ack("true").is_ok());
        assert!(check_write_ack(r#"{"errorStatus":"0","result":true}"#).is_ok());
        assert!(check_write_ack(r#"{"errorStatus":"1","result":false}"#).is_err());
        assert!(check_write_ack("false").is_err());
    }

    #[test]
    fn parses_collected_filter_metadata_and_reminder() {
        let collected = parse_collected_services(&json!([
            {"SERVICE_ID": "s1", "SERVICE_NAME": "在读证明", "UNIT_NAME": "教务处", "UW_TYPE": "0", "IS_TIME_VALID": "1"}
        ]))
        .unwrap();
        assert_eq!(collected.items.len(), 1);
        assert_eq!(collected.items[0].id, "s1");

        let meta = parse_filter_metadata(
            &json!([{"UNIT_ID": "u1", "UNIT_NAME": "研究生院"}]),
            &json!([{"CATEGORY_ID": "c1", "CATEGORY_NAME": "学籍"}]),
            &json!([{"RESOURCE_ID": "r1", "NAME": "在学", "CATEGORY_ID": "c1", "CATEGORY_NAME": "学籍"}]),
            &json!(["成绩单"]),
        )
        .unwrap();
        assert_eq!(meta.units.len(), 1);
        assert_eq!(meta.categories.len(), 1);
        assert_eq!(meta.scenes.len(), 1);
        assert_eq!(meta.recent_searches, vec!["成绩单"]);

        let rem = parse_service_reminder(
            "s1",
            &json!({"REMINDER_TITLE": "办理须知", "reminder": "请提前准备材料", "REMINDER_STATUS": "1"}),
        )
        .unwrap();
        assert!(rem.enabled);
        assert_eq!(rem.title, "办理须知");
        assert_eq!(parse_star_rating("5"), Some(5));
        assert_eq!(parse_star_rating("0"), None);
    }
}
