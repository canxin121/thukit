use super::*;
use crate::api::schedule::{ScheduleCourseLinkDto, ScheduleEditDto, ScheduleWorkspaceDto};
use chrono::{Datelike, TimeZone};
use std::collections::BTreeMap;

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
#[derive(Clone, Serialize, Deserialize)]
struct LocalRecord {
    event: CampusScheduleDto,
    group: String,
    series: String,
    removed: bool,
}

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
#[derive(Default, Serialize, Deserialize)]
struct LocalSchedule {
    owner: String,
    semester: String,
    stage: String,
    records: BTreeMap<String, LocalRecord>,
    links: BTreeMap<String, Option<String>>,
}

fn local_time(value: &str) -> Result<DateTime<chrono::FixedOffset>, String> {
    DateTime::parse_from_rfc3339(value)
        .map(|date| date.with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap()))
        .map_err(|_| "上课时间格式无效".into())
}

fn normalized(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn group(event: &CampusScheduleDto) -> String {
    event.course_id.clone().unwrap_or_else(|| {
        format!(
            "{}:{}:{}",
            event.kind,
            normalized(&event.title),
            normalized(event.description.as_deref().unwrap_or(""))
        )
    })
}

fn record(event: &CampusScheduleDto) -> LocalRecord {
    let key = group(event);
    let series = local_time(&event.starts_at)
        .map(|time| {
            format!(
                "{key}:{}:{}:{}",
                time.weekday().number_from_monday(),
                time.time(),
                event
                    .ends_at
                    .as_deref()
                    .and_then(|v| local_time(v).ok())
                    .map(|t| t.time())
                    .unwrap_or(time.time())
            )
        })
        .unwrap_or_else(|_| event.id.clone());
    LocalRecord {
        event: event.clone(),
        group: key,
        series,
        removed: false,
    }
}

fn all_records(
    report: &CampusSemesterScheduleDto,
    state: &LocalSchedule,
) -> BTreeMap<String, LocalRecord> {
    let mut rows: BTreeMap<_, _> = report
        .events
        .iter()
        .map(|event| (event.id.clone(), record(event)))
        .collect();
    rows.extend(state.records.clone());
    rows
}

fn safe_text(value: &str, max: usize) -> bool {
    value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn validate_event(
    event: &CampusScheduleDto,
    report: &CampusSemesterScheduleDto,
) -> Result<(), String> {
    validate_stored_event(event, report)?;
    let start = local_time(&event.starts_at)?;
    let end = local_time(event.ends_at.as_deref().ok_or("请填写结束时间")?)?;
    if end.date_naive() != start.date_naive() {
        return Err("结束时间须晚于开始时间，且在同一天".into());
    }
    if start.date_naive().to_string() < report.first_day {
        return Err("上课日期须在当前学期内".into());
    }
    Ok(())
}

fn validate_stored_event(
    event: &CampusScheduleDto,
    report: &CampusSemesterScheduleDto,
) -> Result<(), String> {
    if event.title.trim().is_empty()
        || !safe_text(&event.title, 160)
        || !safe_text(&event.id, 200)
        || event.location.as_ref().is_some_and(|v| !safe_text(v, 200))
        || event
            .description
            .as_ref()
            .is_some_and(|v| !safe_text(v, 2000))
    {
        return Err("课程名称、地点或备注无效".into());
    }
    let start = local_time(&event.starts_at)?;
    let end = local_time(event.ends_at.as_deref().ok_or("请填写结束时间")?)?;
    if end <= start {
        return Err("结束时间须晚于开始时间，且在同一天".into());
    }
    let first =
        NaiveDate::parse_from_str(&report.first_day, "%Y-%m-%d").map_err(|_| "学期日期无效")?;
    let last =
        NaiveDate::parse_from_str(&report.last_day, "%Y-%m-%d").map_err(|_| "学期日期无效")?;
    if end.date_naive() < first || start.date_naive() > last {
        return Err("上课日期须在当前学期内".into());
    }
    Ok(())
}

fn sanitize_path_segment(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_owned()
    } else {
        cleaned
    }
}

fn storage(
    runtime: &CampusRuntime,
    report: &CampusSemesterScheduleDto,
) -> Result<(JsonFileCache<LocalSchedule>, LocalSchedule), String> {
    let user = runtime.cache_user_for_read()?.ok_or("登录后编辑个人课表")?;
    storage_with_local_context(
        &runtime.cache_path,
        runtime.sync_dir.as_deref(),
        &user.username,
        report,
    )
}

fn storage_with_local_context(
    cache_path: &Path,
    sync_dir: Option<&Path>,
    username: &str,
    report: &CampusSemesterScheduleDto,
) -> Result<(JsonFileCache<LocalSchedule>, LocalSchedule), String> {
    let owner = cache_account_scope(username);
    let cache_file_path = if let Some(sync_dir) = sync_dir {
        sync_dir
            .join("campus")
            .join("accounts")
            .join(&owner)
            .join(format!(
                "schedule_edits_{}_{}.json",
                sanitize_path_segment(&report.semester),
                sanitize_path_segment(&report.stage),
            ))
    } else {
        let key = serde_json::to_string(&(
            "personal-schedule-v1",
            &owner,
            &report.semester,
            &report.stage,
        ))
        .map_err(|_| "课表存储无法初始化")?;
        account_cache_path(cache_path, &key)
    };
    let cache = JsonFileCache::new(cache_file_path, 1, "personal-schedule");
    let state: LocalSchedule = cache
        .read_preserving_invalid()
        .map_err(|_| "本地课表读取失败，请检查存储后重试")?
        .map(|v| v.payload)
        .unwrap_or_else(|| LocalSchedule {
            owner: owner.clone(),
            semester: report.semester.clone(),
            stage: report.stage.clone(),
            ..Default::default()
        });
    if state.owner != owner || state.semester != report.semester || state.stage != report.stage {
        return Err("本地课表账号或学期不匹配".into());
    }
    if state.records.len() > 6000 || state.links.len() > 1000 {
        return Err("本地课表记录过多".into());
    }
    for (id, row) in &state.records {
        if id != &row.event.id || !safe_text(&row.group, 3000) || !safe_text(&row.series, 3500) {
            return Err("本地课表记录无效".into());
        }
        validate_stored_event(&row.event, report)?;
    }
    Ok((cache, state))
}

fn save(cache: &JsonFileCache<LocalSchedule>, state: &LocalSchedule) -> Result<(), String> {
    if state.records.len() > 6000 || state.links.len() > 1000 {
        return Err("本地课表记录过多，请先删除不需要的安排".into());
    }
    if serde_json::to_vec(state).map_err(|_| "课表无法保存")?.len() > 1_900_000 {
        return Err("本地课表内容过多，请缩短备注后再保存".into());
    }
    cache
        .write(state)
        .map_err(|_| "课表保存失败，请检查本地存储后重试".into())
}

pub(super) fn apply(
    runtime: &CampusRuntime,
    mut report: CampusSemesterScheduleDto,
) -> Result<CampusSemesterScheduleDto, String> {
    let (_, state) = storage(runtime, &report)?;
    let known_courses = courses(runtime, &report);
    report.events = all_records(&report, &state)
        .into_values()
        .filter(|r| !r.removed)
        .map(|r| display_event(&r, &state, &known_courses))
        .collect();
    report
        .events
        .sort_by_key(|e| (local_time(&e.starts_at).ok(), e.id.clone()));
    Ok(report)
}

fn raw_report(runtime: &CampusRuntime) -> Result<CampusSemesterScheduleDto, String> {
    let Some(user) = runtime.cache_user_for_read()? else {
        if runtime.semester_schedule_snapshot.is_none() {
            return Err("请先加载当前学期课表".into());
        }
        return Err("登录后编辑个人课表".into());
    };
    let account_scope = cache_account_scope(&user.username);
    let configured_semester = runtime.semester.trim();
    let semester_filter =
        if configured_semester.is_empty() || configured_semester == AUTO_SEMESTER {
            None
        } else {
            Some(configured_semester)
        };
    let memory_snapshot = runtime
        .semester_schedule_snapshot
        .as_ref()
        .filter(|snapshot| {
            snapshot.payload.account_scope == account_scope
                && semester_filter.is_none_or(|semester| snapshot.payload.semester == semester)
                && snapshot.payload.stage == runtime.stage
        })
        .cloned();
    let disk_snapshot = semester_filter
        .and_then(|semester| {
            let cache = JsonFileCache::<SemesterScheduleCachePayload>::new(
                academic_schedule_cache_path(
                    &runtime.cache_path,
                    &user.username,
                    semester,
                    runtime.stage,
                ),
                SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION,
                SEMESTER_SCHEDULE_CACHE_SERVICE,
            );
            cache
                .read()
                .ok()
                .flatten()
                .filter(|envelope| {
                    envelope.payload.account_scope == account_scope
                        && envelope.payload.semester == semester
                        && envelope.payload.stage == runtime.stage
                })
                .map(|envelope| CampusRuntime::cache_snapshot(envelope.payload))
        })
        .or_else(|| {
            find_semester_schedule_cache(
                &runtime.cache_path,
                &user.username,
                runtime.stage,
                semester_filter,
            )
            .map(|candidate| CampusRuntime::cache_snapshot(candidate.payload))
        });
    let snapshot = match (memory_snapshot, disk_snapshot) {
        (Some(mem), Some(disk)) => {
            if disk.payload.generated_at > mem.payload.generated_at {
                disk
            } else {
                mem
            }
        }
        (Some(mem), None) => mem,
        (None, Some(disk)) => disk,
        (None, None) => {
            if runtime.semester_schedule_snapshot.is_some() {
                return Err("课表账号或学期已变化，请重新加载".into());
            }
            return Err("请先加载当前学期课表".into());
        }
    };
    runtime.map_semester_schedule_snapshot_raw(&snapshot)
}

fn courses(runtime: &CampusRuntime, report: &CampusSemesterScheduleDto) -> Vec<LearnCourseDto> {
    let Ok(Some(user)) = runtime.cache_user_for_read() else {
        return vec![];
    };
    let cache = JsonFileCache::<LearnCourseListCachePayload>::new(
        learn_course_list_cache_path(
            &runtime.cache_path,
            &user.username,
            &report.semester,
            runtime.stage,
        ),
        LEARN_CACHE_SCHEMA_VERSION,
        LEARN_COURSE_LIST_CACHE_SERVICE,
    );
    match cache.read() {
        Ok(Some(value))
            if learn_course_list_cache_payload_is_valid(
                &value.payload,
                &user.username,
                &report.semester,
                runtime.stage,
            ) && learn_course_cache_is_usable(&value.payload.generated_at) =>
        {
            value.payload.courses
        }
        _ => runtime
            .learn_course_records
            .as_ref()
            .map(|records| {
                records
                    .iter()
                    .filter_map(|record| map_learn_course(record, &report.semester))
                    .filter(|course| course.semester.as_deref() == Some(report.semester.as_str()))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn matched(
    row: &LocalRecord,
    state: &LocalSchedule,
    courses: &[LearnCourseDto],
) -> (Option<String>, &'static str, Vec<String>) {
    if let Some(selected) = state.links.get(&row.group) {
        return match selected {
            None => (None, "detached", vec![]),
            Some(id) if courses.iter().any(|c| &c.course_id == id) => {
                (Some(id.clone()), "manual", vec![])
            }
            _ => (None, "unmatched", vec![]),
        };
    }
    // Graduate Registrar frequently omits category/courseCode and therefore
    // maps a class to a generic event. A unique current-term Learn title is
    // still evidence for that association; named holidays remain unmatched.
    if !["course", "event"].contains(&row.event.kind.as_str()) {
        return (None, "unmatched", vec![]);
    }
    let code_matches: Vec<_> = courses
        .iter()
        .filter(|course| {
            [
                course.course_id.as_str(),
                course.course_code.as_deref().unwrap_or(""),
            ]
            .iter()
            .any(|code| {
                !code.is_empty()
                    && row.event.course_id.as_ref().is_some_and(|id| {
                        id == *code
                            || *id
                                == crate::learn_todos::stable_uuid("learn-course", code).to_string()
                    })
            })
        })
        .collect();
    let mut candidates: Vec<_> = if code_matches.is_empty() {
        courses
            .iter()
            .filter(|c| normalized(&c.title) == normalized(&row.event.title))
            .collect()
    } else {
        code_matches.clone()
    };
    if candidates.len() > 1 {
        let teacher = normalized(row.event.description.as_deref().unwrap_or(""));
        let narrowed: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|c| {
                c.instructor.as_ref().is_some_and(|name| {
                    !normalized(name).is_empty() && teacher.contains(&normalized(name))
                })
            })
            .collect();
        if !narrowed.is_empty() {
            candidates = narrowed;
        }
    }
    let ids = candidates.iter().map(|c| c.course_id.clone()).collect();
    if candidates.len() == 1 {
        (
            Some(candidates[0].course_id.clone()),
            if code_matches.is_empty() {
                "auto_title"
            } else {
                "auto_code"
            },
            ids,
        )
    } else {
        (
            None,
            if candidates.is_empty() {
                "unmatched"
            } else {
                "ambiguous"
            },
            ids,
        )
    }
}

fn display_event(
    row: &LocalRecord,
    state: &LocalSchedule,
    courses: &[LearnCourseDto],
) -> CampusScheduleDto {
    let mut event = row.event.clone();
    if event.kind == "event" && matched(row, state, courses).0.is_some() {
        event.kind = "course".into();
    }
    event
}

pub(super) fn workspace(
    runtime: &CampusRuntime,
    course_error: Option<String>,
) -> Result<ScheduleWorkspaceDto, String> {
    let raw = raw_report(runtime)?;
    let (_, state) = storage(runtime, &raw)?;
    let rows = all_records(&raw, &state);
    let courses = courses(runtime, &raw);
    let schedule = apply(runtime, raw)?;
    let links = rows
        .values()
        .filter(|r| !r.removed)
        .map(|row| {
            let (course_id, method, candidate_ids) = matched(row, &state, &courses);
            ScheduleCourseLinkDto {
                event_id: row.event.id.clone(),
                course_id,
                method: method.into(),
                candidate_ids,
                locally_edited: state.records.contains_key(&row.event.id),
                series_count: rows
                    .values()
                    .filter(|other| !other.removed && other.series == row.series)
                    .count() as u32,
            }
        })
        .collect();
    let times: Vec<_> = schedule
        .events
        .iter()
        .filter_map(|e| {
            Some((
                &e.id,
                local_time(&e.starts_at).ok()?,
                local_time(e.ends_at.as_deref()?).ok()?,
            ))
        })
        .collect();
    let mut conflict_ids = std::collections::BTreeSet::new();
    for (i, (id, start, end)) in times.iter().enumerate() {
        for (other_id, other_start, other_end) in times.iter().skip(i + 1) {
            if start < other_end && other_start < end {
                conflict_ids.insert((*id).clone());
                conflict_ids.insert((*other_id).clone());
            }
        }
    }
    Ok(ScheduleWorkspaceDto {
        schedule,
        courses,
        links,
        removed_events: rows
            .into_values()
            .filter(|r| r.removed)
            .map(|r| r.event)
            .collect(),
        conflict_ids: conflict_ids.into_iter().collect(),
        course_error,
    })
}

fn courses_from_disk(
    cache_path: &Path,
    username: &str,
    stage: AcademicStage,
    report: &CampusSemesterScheduleDto,
) -> Vec<LearnCourseDto> {
    let cache = JsonFileCache::<LearnCourseListCachePayload>::new(
        learn_course_list_cache_path(cache_path, username, &report.semester, stage),
        LEARN_CACHE_SCHEMA_VERSION,
        LEARN_COURSE_LIST_CACHE_SERVICE,
    );
    match cache.read() {
        Ok(Some(value))
            if learn_course_list_cache_payload_is_valid(
                &value.payload,
                username,
                &report.semester,
                stage,
            ) && learn_course_cache_is_usable(&value.payload.generated_at) =>
        {
            value.payload.courses
        }
        _ => Vec::new(),
    }
}

pub(super) fn apply_with_local_context(
    cache_path: &Path,
    sync_dir: Option<&Path>,
    username: &str,
    stage: AcademicStage,
    mut report: CampusSemesterScheduleDto,
) -> Result<CampusSemesterScheduleDto, String> {
    let (_, state) = storage_with_local_context(cache_path, sync_dir, username, &report)?;
    let known_courses = courses_from_disk(cache_path, username, stage, &report);
    report.events = all_records(&report, &state)
        .into_values()
        .filter(|r| !r.removed)
        .map(|r| display_event(&r, &state, &known_courses))
        .collect();
    report
        .events
        .sort_by_key(|e| (local_time(&e.starts_at).ok(), e.id.clone()));
    Ok(report)
}

pub(super) fn workspace_with_local_context(
    cache_path: &Path,
    sync_dir: Option<&Path>,
    username: &str,
    stage: AcademicStage,
    raw: CampusSemesterScheduleDto,
    course_error: Option<String>,
) -> Result<ScheduleWorkspaceDto, String> {
    let (_, state) = storage_with_local_context(cache_path, sync_dir, username, &raw)?;
    let rows = all_records(&raw, &state);
    let courses = courses_from_disk(cache_path, username, stage, &raw);
    let schedule = apply_with_local_context(cache_path, sync_dir, username, stage, raw)?;
    let links = rows
        .values()
        .filter(|r| !r.removed)
        .map(|row| {
            let (course_id, method, candidate_ids) = matched(row, &state, &courses);
            ScheduleCourseLinkDto {
                event_id: row.event.id.clone(),
                course_id,
                method: method.into(),
                candidate_ids,
                locally_edited: state.records.contains_key(&row.event.id),
                series_count: rows
                    .values()
                    .filter(|other| !other.removed && other.series == row.series)
                    .count() as u32,
            }
        })
        .collect();
    let times: Vec<_> = schedule
        .events
        .iter()
        .filter_map(|e| {
            Some((
                &e.id,
                local_time(&e.starts_at).ok()?,
                local_time(e.ends_at.as_deref()?).ok()?,
            ))
        })
        .collect();
    let mut conflict_ids = std::collections::BTreeSet::new();
    for (i, (id, start, end)) in times.iter().enumerate() {
        for (other_id, other_start, other_end) in times.iter().skip(i + 1) {
            if start < other_end && other_start < end {
                conflict_ids.insert((*id).clone());
                conflict_ids.insert((*other_id).clone());
            }
        }
    }
    Ok(ScheduleWorkspaceDto {
        schedule,
        courses,
        links,
        removed_events: rows
            .into_values()
            .filter(|r| r.removed)
            .map(|r| r.event)
            .collect(),
        conflict_ids: conflict_ids.into_iter().collect(),
        course_error,
    })
}

pub(super) async fn load(runtime: &mut CampusRuntime) -> Result<ScheduleWorkspaceDto, String> {
    load_with_policy(runtime, RuntimeReadPolicy::PreferFreshCache).await
}

pub(super) async fn load_with_policy(
    runtime: &mut CampusRuntime,
    policy: RuntimeReadPolicy,
) -> Result<ScheduleWorkspaceDto, String> {
    runtime.load_semester_schedule_with_policy(policy).await?;
    let expected_semester = runtime.semester.clone();
    let stage = runtime.stage;
    let dates = (runtime.semester_first_day, runtime.semester_last_day);
    let snapshot = runtime.semester_schedule_snapshot.clone();
    let error = match runtime.load_learn_courses_with_policy(policy).await {
        Ok(list)
            if list.semester == expected_semester && list.stage == academic_stage_name(stage) =>
        {
            list.error
        }
        Ok(_) => Some("网络学堂与课表学期不同，请重新加载后关联".into()),
        Err(_) if policy == RuntimeReadPolicy::CacheOnly => None,
        Err(error) => Some(public_error(error)),
    };
    // The calendar owns this workspace's term; a different Learn term or Learn
    // session invalidation must never clear the schedule snapshot or make the
    // following personal edits write into another semester.
    runtime.semester = expected_semester;
    runtime.stage = stage;
    runtime.semester_first_day = dates.0;
    runtime.semester_last_day = dates.1;
    runtime.semester_schedule_snapshot = snapshot;
    runtime.sync_fast_cache_context();
    workspace(runtime, error)
}

pub(super) fn edit(
    runtime: &CampusRuntime,
    input: ScheduleEditDto,
) -> Result<ScheduleWorkspaceDto, String> {
    let raw = raw_report(runtime)?;
    let (cache, mut state) = storage(runtime, &raw)?;
    if !["single", "series"].contains(&input.scope.as_str()) {
        return Err("请选择仅本次或整个重复安排".into());
    }
    let start = local_time(&input.starts_at)?;
    let end = local_time(&input.ends_at)?;
    let clean = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let template = CampusScheduleDto {
        id: Uuid::new_v4().to_string(),
        title: input.title.trim().to_owned(),
        kind: "course".into(),
        starts_at: start.to_rfc3339(),
        ends_at: Some(end.to_rfc3339()),
        all_day: false,
        location: clean(input.location),
        course_id: None,
        description: clean(input.description),
    };
    validate_event(&template, &raw)?;
    let rows = all_records(&raw, &state);
    if let Some(id) = input.event_id {
        let selected = rows
            .get(&id)
            .filter(|r| !r.removed)
            .ok_or("该上课安排已变化，请重新加载")?;
        let duration = end - start;
        for row in rows.values().filter(|r| {
            !r.removed
                && (r.event.id == id || (input.scope == "series" && r.series == selected.series))
        }) {
            let mut updated = row.clone();
            updated.event.title = template.title.clone();
            updated.event.location = template.location.clone();
            updated.event.description = template.description.clone();
            let previous = local_time(&row.event.starts_at)?;
            let moved_start = if input.scope == "series" {
                let monday = previous.date_naive()
                    - chrono::Duration::days(i64::from(previous.weekday().num_days_from_monday()));
                let day = monday
                    + chrono::Duration::days(i64::from(start.weekday().num_days_from_monday()));
                start
                    .timezone()
                    .from_local_datetime(&day.and_time(start.time()))
                    .unwrap()
            } else {
                start
            };
            updated.event.starts_at = moved_start.to_rfc3339();
            updated.event.ends_at = Some((moved_start + duration).to_rfc3339());
            validate_event(&updated.event, &raw)?;
            state.records.insert(updated.event.id.clone(), updated);
        }
    } else {
        let group = format!("local:{}", Uuid::new_v4());
        if let Some(id) = input.course_id {
            if !courses(runtime, &raw).iter().any(|c| c.course_id == id) {
                return Err("请从当前学期网络学堂课程中选择".into());
            }
            state.links.insert(group.clone(), Some(id));
        }
        let dates = if input.repeat_weeks.is_empty() {
            vec![start.date_naive()]
        } else {
            let first = NaiveDate::parse_from_str(&raw.first_day, "%Y-%m-%d")
                .map_err(|_| "学期日期无效")?;
            let mut weeks = input.repeat_weeks;
            weeks.sort_unstable();
            weeks.dedup();
            if weeks.iter().any(|week| *week < 1 || *week > raw.week_count) {
                return Err("重复周次须在当前学期内".into());
            }
            weeks
                .into_iter()
                .map(|week| {
                    first
                        + chrono::Duration::days(i64::from(
                            (week - 1) * 7 + start.weekday().num_days_from_monday(),
                        ))
                })
                .collect()
        };
        for day in dates {
            let mut event = template.clone();
            event.id = format!("local:{}", Uuid::new_v4());
            event.starts_at = start
                .timezone()
                .from_local_datetime(&day.and_time(start.time()))
                .unwrap()
                .to_rfc3339();
            event.ends_at = Some(
                start
                    .timezone()
                    .from_local_datetime(&day.and_time(end.time()))
                    .unwrap()
                    .to_rfc3339(),
            );
            validate_event(&event, &raw)?;
            state.records.insert(
                event.id.clone(),
                LocalRecord {
                    event,
                    group: group.clone(),
                    series: group.clone(),
                    removed: false,
                },
            );
        }
    }
    save(&cache, &state)?;
    workspace(runtime, None)
}

pub(super) fn action(
    runtime: &CampusRuntime,
    event_id: String,
    scope: String,
    action: String,
) -> Result<ScheduleWorkspaceDto, String> {
    let raw = raw_report(runtime)?;
    let (cache, mut state) = storage(runtime, &raw)?;
    if !["single", "series"].contains(&scope.as_str())
        || !["delete", "restore", "reset"].contains(&action.as_str())
    {
        return Err("课表操作无效".into());
    }
    let rows = all_records(&raw, &state);
    let selected = rows.get(&event_id).ok_or("该安排不存在，请重新加载")?;
    for row in rows
        .values()
        .filter(|r| r.event.id == event_id || (scope == "series" && r.series == selected.series))
    {
        if action == "reset" {
            state.records.remove(&row.event.id);
        } else {
            let mut updated = row.clone();
            updated.removed = action == "delete";
            state.records.insert(updated.event.id.clone(), updated);
        }
    }
    save(&cache, &state)?;
    workspace(runtime, None)
}

pub(super) fn link(
    runtime: &CampusRuntime,
    event_id: String,
    course_id: Option<String>,
    automatic: bool,
) -> Result<ScheduleWorkspaceDto, String> {
    let raw = raw_report(runtime)?;
    let (cache, mut state) = storage(runtime, &raw)?;
    let rows = all_records(&raw, &state);
    let selected = rows.get(&event_id).ok_or("该安排不存在，请重新加载")?;
    if automatic {
        state.links.remove(&selected.group);
    } else {
        if course_id
            .as_ref()
            .is_some_and(|id| !courses(runtime, &raw).iter().any(|c| &c.course_id == id))
        {
            return Err("请从当前学期网络学堂课程中选择".into());
        }
        state.links.insert(selected.group.clone(), course_id);
    }
    save(&cache, &state)?;
    workspace(runtime, None)
}

pub(super) fn overlay_overview(
    runtime: &mut CampusRuntime,
    mut facade: CampusOverviewFacadeDto,
) -> Result<CampusOverviewFacadeDto, String> {
    let Some(overview) = facade.overview.as_mut() else {
        return Ok(facade);
    };
    let Some(semester) = overview.semester.as_ref() else {
        return Ok(facade);
    };
    let Some(user) = runtime.cache_user_for_read()? else {
        return Ok(facade);
    };
    let account_scope = cache_account_scope(&user.username);
    let cache = JsonFileCache::<SemesterScheduleCachePayload>::new(
        academic_schedule_cache_path(&runtime.cache_path, &user.username, semester, runtime.stage),
        SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION,
        SEMESTER_SCHEDULE_CACHE_SERVICE,
    );
    let memory_snapshot = runtime
        .semester_schedule_snapshot
        .as_ref()
        .filter(|s| {
            s.payload.account_scope == account_scope
                && s.payload.semester == *semester
                && s.payload.stage == runtime.stage
        })
        .cloned();
    let disk_snapshot = cache
        .read()
        .ok()
        .flatten()
        .filter(|v| {
            v.payload.account_scope == account_scope
                && v.payload.semester == *semester
                && v.payload.stage == runtime.stage
        })
        .map(|v| CampusRuntime::cache_snapshot(v.payload))
        .or_else(|| {
            find_semester_schedule_cache(
                &runtime.cache_path,
                &user.username,
                runtime.stage,
                Some(semester),
            )
            .map(|candidate| CampusRuntime::cache_snapshot(candidate.payload))
        });
    let snapshot = match (memory_snapshot, disk_snapshot) {
        (Some(mem), Some(disk)) => {
            if disk.payload.generated_at > mem.payload.generated_at {
                runtime.semester_schedule_snapshot = Some(disk.clone());
                Some(disk)
            } else {
                Some(mem)
            }
        }
        (Some(mem), None) => Some(mem),
        (None, Some(disk)) => Some(disk),
        (None, None) => None,
    };
    if let Some(snapshot) = snapshot {
        let report = runtime.map_semester_schedule_snapshot_raw(&snapshot)?;
        let (_, state) = storage(runtime, &report)?;
        let known_courses = courses(runtime, &report);
        // Keep a newer daily remote response while applying the same local
        // edits as the semester board, even when its full cache is older.
        let mut rows = all_records(&report, &state);
        let date =
            NaiveDate::parse_from_str(&overview.date, "%Y-%m-%d").map_err(|_| "概览日期无效")?;
        if facade
            .section_errors
            .as_ref()
            .is_none_or(|e| e.schedule.is_none())
        {
            rows.retain(|id, row| {
                state.records.contains_key(id)
                    || !local_time(&row.event.starts_at).is_ok_and(|t| t.date_naive() == date)
            });
        }
        for event in &overview.today_schedule {
            if !state.records.contains_key(&event.id) {
                rows.insert(event.id.clone(), record(event));
            }
        }
        overview.today_schedule = rows
            .values()
            .filter(|r| {
                !r.removed && local_time(&r.event.starts_at).is_ok_and(|t| t.date_naive() == date)
            })
            .map(|r| display_event(r, &state, &known_courses))
            .collect();
        overview
            .today_schedule
            .sort_by_key(|e| local_time(&e.starts_at).ok());
        let now = Utc::now();
        overview.next_schedule = rows
            .values()
            .filter(|r| {
                !r.removed
                    && local_time(&r.event.starts_at).is_ok_and(|t| t.with_timezone(&Utc) > now)
            })
            .min_by_key(|r| local_time(&r.event.starts_at).ok())
            .map(|r| display_event(r, &state, &known_courses));
    }
    Ok(facade)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{ScheduleItem, ScheduleKind};
    use chrono::TimeZone;

    fn sample_schedule_event() -> ScheduleItem {
        let tz = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
        ScheduleItem {
            id: Uuid::new_v4(),
            title: "高等数值分析".to_owned(),
            kind: ScheduleKind::Course,
            starts_at: tz.with_ymd_and_hms(2026, 9, 14, 8, 0, 0).unwrap().into(),
            ends_at: Some(tz.with_ymd_and_hms(2026, 9, 14, 9, 35, 0).unwrap().into()),
            all_day: false,
            location: Some("六教 6A101".to_owned()),
            course_id: Some(Uuid::new_v4()),
            description: Some("张老师".to_owned()),
        }
    }

    #[tokio::test]
    async fn load_schedule_workspace_survives_learn_failure_and_preserves_snapshot() {
        let temp_dir =
            std::env::temp_dir().join(format!("thukit_sched_ws_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).expect("create temp dir");
        let cache_path = temp_dir.join("cache.json");

        let mut runtime = CampusRuntime::new_with_stage_mode(
            AUTO_SEMESTER.to_owned(),
            true, // graduate
            cache_path.to_string_lossy().into_owned(),
            false,
            false,
            None,
            Some(temp_dir.clone()),
            None,
        )
        .expect("construct runtime");

        runtime.resume_account_metadata = Some(
            serde_json::from_value(serde_json::json!({
                "schema": 1,
                "username": "grad_tester",
                "academic_stage": "graduate",
                "last_successful_login": Utc::now().to_rfc3339(),
            }))
            .expect("resume metadata"),
        );

        let first_day = NaiveDate::from_ymd_opt(2026, 9, 14).unwrap();
        let last_day = NaiveDate::from_ymd_opt(2027, 1, 17).unwrap();
        let snapshot = SemesterScheduleSnapshot {
            payload: SemesterScheduleCachePayload {
                account_scope: cache_account_scope("grad_tester"),
                semester: "2026-2027-1".to_owned(),
                stage: AcademicStage::Graduate,
                first_day,
                last_day,
                generated_at: Utc::now(),
                events: vec![sample_schedule_event()],
            },
            source: "live",
            status: "ready",
            error: None,
        };
        // Memory-only snapshot (no disk cache file written) so if Learn clears
        // `runtime.semester_schedule_snapshot` without restoration, `raw_report`
        // would fail with "请先加载当前学期课表".
        runtime.semester_schedule_snapshot = Some(snapshot);

        // Write a Learn semester cache for a DIFFERENT semester so if Learn
        // reads it or invalidates its session, it mutates semester/snapshot.
        let learn_sem_cache = JsonFileCache::<LearnSemesterCachePayload>::new(
            learn_semester_cache_path_for_account_stage(
                &runtime.cache_path,
                "grad_tester",
                AcademicStage::Graduate,
            ),
            LEARN_CACHE_SCHEMA_VERSION,
            LEARN_SEMESTER_CACHE_SERVICE,
        );
        let _ = learn_sem_cache.write(&LearnSemesterCachePayload {
            account_scope: cache_account_scope("grad_tester"),
            semester: "2025-2026-2".to_owned(),
            stage: AcademicStage::Graduate,
            first_day: NaiveDate::from_ymd_opt(2026, 2, 23).unwrap(),
            last_day: NaiveDate::from_ymd_opt(2026, 6, 28).unwrap(),
            available_semesters: vec!["2025-2026-2".to_owned()],
            generated_at: Utc::now(),
        });

        let workspace = runtime
            .load_schedule_workspace_with_policy(RuntimeReadPolicy::PreferFreshCache)
            .await
            .expect("workspace load must succeed even when Learn fails or clears snapshot");

        assert_eq!(workspace.schedule.semester, "2026-2027-1");
        assert_eq!(workspace.schedule.stage, "graduate");
        assert_eq!(workspace.schedule.first_day, "2026-09-14");
        assert_eq!(workspace.schedule.last_day, "2027-01-17");
        assert_eq!(workspace.schedule.events.len(), 1);
        assert_eq!(workspace.schedule.events[0].title, "高等数值分析");
        assert!(
            workspace.course_error.is_some(),
            "Learn failure should surface in course_error without failing workspace"
        );
        assert!(
            runtime.semester_schedule_snapshot.is_some(),
            "semester_schedule_snapshot must remain restored on runtime"
        );
        assert_eq!(runtime.semester, "2026-2027-1");
        assert_eq!(runtime.semester_first_day, Some(first_day));
        assert_eq!(runtime.semester_last_day, Some(last_day));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn schedule_workspace_dto_json_matches_dart_contract() {
        let dto = ScheduleWorkspaceDto {
            schedule: CampusSemesterScheduleDto {
                semester: "2026-2027-1".to_owned(),
                stage: "graduate".to_owned(),
                first_day: "2026-09-14".to_owned(),
                last_day: "2027-01-17".to_owned(),
                week_count: 18,
                current_week: 15,
                generated_at: "2026-12-21T08:00:00Z".to_owned(),
                source: "live".to_owned(),
                status: "ready".to_owned(),
                error: None,
                events: vec![CampusScheduleDto::from(sample_schedule_event())],
            },
            courses: vec![LearnCourseDto {
                course_id: "c-1".to_owned(),
                course_code: Some("60240013".to_owned()),
                title: "高等数值分析".to_owned(),
                instructor: Some("张老师".to_owned()),
                semester: Some("2026-2027-1".to_owned()),
            }],
            links: vec![ScheduleCourseLinkDto {
                event_id: "course-grad-1".to_owned(),
                course_id: Some("c-1".to_owned()),
                method: "auto_code".to_owned(),
                candidate_ids: vec!["c-1".to_owned()],
                locally_edited: false,
                series_count: 16,
            }],
            removed_events: vec![],
            conflict_ids: vec![],
            course_error: Some("网络学堂暂不可用".to_owned()),
        };

        let value = serde_json::to_value(&dto).expect("serialize ScheduleWorkspaceDto");
        let obj = value.as_object().expect("top-level JSON object");
        for key in [
            "schedule",
            "courses",
            "links",
            "removed_events",
            "conflict_ids",
            "course_error",
        ] {
            assert!(obj.contains_key(key), "missing top-level key {key}");
        }

        let sched = obj["schedule"].as_object().expect("schedule object");
        for key in [
            "semester",
            "stage",
            "first_day",
            "last_day",
            "week_count",
            "current_week",
            "generated_at",
            "source",
            "status",
            "error",
            "events",
        ] {
            assert!(sched.contains_key(key), "missing schedule key {key}");
        }
        assert_eq!(sched["week_count"].as_u64(), Some(18));
        assert_eq!(sched["current_week"].as_u64(), Some(15));

        let ev = sched["events"][0].as_object().expect("event object");
        for key in [
            "id",
            "title",
            "kind",
            "starts_at",
            "ends_at",
            "all_day",
            "location",
            "course_id",
            "description",
        ] {
            assert!(ev.contains_key(key), "missing event key {key}");
        }

        let course = obj["courses"][0].as_object().expect("course object");
        for key in ["course_id", "course_code", "title", "instructor", "semester"] {
            assert!(course.contains_key(key), "missing course key {key}");
        }

        let link = obj["links"][0].as_object().expect("link object");
        for key in [
            "event_id",
            "course_id",
            "method",
            "candidate_ids",
            "locally_edited",
            "series_count",
        ] {
            assert!(link.contains_key(key), "missing link key {key}");
        }
        assert_eq!(link["locally_edited"].as_bool(), Some(false));
        assert_eq!(link["series_count"].as_u64(), Some(16));
    }
}
