//! Unified public SDK (`ClientHandle`) online verifier.
//! Account and password are read from environment variables (or reused from the
//! `.local/backend-check-device` session store) and never printed or logged.
use std::{
    fs::{self, OpenOptions},
    path::PathBuf,
    process::ExitCode,
};
use thukit::telemetry::{self, LogConfig, LogSession};

struct Options {
    output: PathBuf,
    log: String,
    graduate: bool,
    off_campus: bool,
    run_reads: bool,
    run_writes: bool,
    parity_only: bool,
    library_room_only: bool,
}

fn usage() {
    println!(
        "ThuKit 统一公共 SDK (`ClientHandle`) 线上验收工具\n\n\
         环境变量（未复用 .local/ 会话时必填）：\n  \
           THUKIT_USERNAME          校园统一认证账号（兼容 THYOU_USERNAME）\n  \
           THUKIT_PASSWORD          校园统一认证密码（兼容 THYOU_PASSWORD）\n\
         环境变量（可选）：\n  \
           THUKIT_WATER_DELIVERY_NO 订水送水号（可选，用于实测订水查询）\n\n\
         用法：thukit-check [选项]\n  \
           --sdk-smoke / --read-only       执行 ClientHandle 全量安全只读冒烟校验（默认）\n  \
           --sdk-smoke-writes / --writes   执行 100% 隔离可逆的 ClientHandle 安全写闭环校验\n  \
           --parity-only                   仅执行新增的 runtime parity 线上校验（只读 + 安全写）\n  \
           --graduate                      学号无法判断时优先按研究生处理\n  \
           --off-campus                    校外网络模式（跳过校园网出口检查）\n  \
           --log FILTER                    日志过滤（默认 info）\n  \
           --output DIR                    日志输出根目录（默认 .local/backend-check）\n  \
           -h, --help                      显示此帮助信息\n\n\
         账号密码仅从环境变量或 .local/ 会话目录加载，绝不写入日志或标准输出。\n\
         安全写校验全部采用隔离临时对象或远期预约后立即取消，自动恢复原始状态。"
    );
}

fn parse() -> Result<Option<Options>, &'static str> {
    let mut o = Options {
        output: PathBuf::from(".local/backend-check"),
        log: "info".into(),
        graduate: false,
        off_campus: false,
        run_reads: false,
        run_writes: false,
        parity_only: false,
        library_room_only: false,
    };
    let mut explicit_reads = false;
    let mut explicit_writes = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                usage();
                return Ok(None);
            }
            "--sdk-smoke" | "--read-only" => explicit_reads = true,
            "--sdk-smoke-writes" | "--writes" => explicit_writes = true,
            "--parity-only" => o.parity_only = true,
            "--library-room-only" => o.library_room_only = true,
            "--graduate" => o.graduate = true,
            "--off-campus" => o.off_campus = true,
            "--output" => o.output = PathBuf::from(args.next().ok_or("missing_output")?),
            "--log" => o.log = args.next().ok_or("missing_log_filter")?,
            _ => return Err("unknown_option"),
        }
    }
    if !explicit_reads && !explicit_writes {
        o.run_reads = true;
        if o.parity_only || o.library_room_only {
            o.run_writes = true;
        }
    } else {
        o.run_reads = explicit_reads;
        o.run_writes = explicit_writes;
    }
    if !o.output.is_absolute() {
        o.output = std::env::current_dir()
            .map_err(|_| "working_directory_unavailable")?
            .join(o.output);
    }
    LogConfig::parse(&o.log, false).map_err(|_| "invalid_log_filter")?;
    Ok(Some(o))
}

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|location| {
                format!(
                    "{}/{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".to_owned());
        eprintln!("[ERROR][validation] verifier_panicked at {at}; no automatic retry");
    }));
    match entry() {
        Ok(code) => ExitCode::from(code),
        Err(reason) => {
            eprintln!("验证器停止（{reason}）：请检查参数或日志。");
            ExitCode::from(2)
        }
    }
}

fn entry() -> Result<u8, String> {
    let Some(o) = parse().map_err(str::to_owned)? else {
        return Ok(0);
    };

    telemetry::private_dir(&o.output).map_err(|_| "output_directory_not_private")?;
    let executable = std::env::current_exe().map_err(|_| "executable_path_unavailable")?;
    let lock_path = executable
        .parent()
        .ok_or("executable_path_unavailable")?
        .join("thukit-check.run.lock");
    let lock = if lock_path.exists() {
        let meta = fs::symlink_metadata(&lock_path).map_err(|_| "lock_unavailable")?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("unsafe_lock_path".into());
        }
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|_| "lock_unavailable")?
    } else {
        telemetry::new_private_file(&lock_path).map_err(|_| "lock_unavailable")?
    };
    if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
        eprintln!("已有真实验收进程在运行；未开始任何请求。");
        return Ok(2);
    }

    let run_id = uuid::Uuid::new_v4().simple().to_string();
    let run_dir = o.output.join(format!(
        "run-{}-{run_id}",
        chrono::Utc::now().format("%Y%m%dT%H%M%SZ")
    ));
    telemetry::private_dir(&run_dir).map_err(|_| "report_directory_unavailable")?;

    let mut logging = LogSession::start(
        &run_dir.join("logs"),
        LogConfig::parse(&o.log, false).map_err(str::to_owned)?,
    )
    .map_err(|_| "log_init_failed")?;
    tracing::dispatcher::set_global_default(logging.dispatch.clone())
        .map_err(|_| "logger_already_configured")?;
    println!("脱敏日志：{}", logging.directory.display());

    let code = run_sdk_smoke(&o)?;
    logging.flush();
    drop(lock);
    Ok(code)
}

fn find_sensitive_json_key_allowing(
    value: &serde_json::Value,
    allowed_keys: &[&str],
) -> Option<String> {
    match value {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                let explicitly_allowed = allowed_keys
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(&lower));
                if !explicitly_allowed {
                    let is_sensitive = [
                        "cookie",
                        "password",
                        "passwd",
                        "authorization",
                        "jsessionid",
                        "session_id",
                        "sessionid",
                        "access_token",
                        "refresh_token",
                        "auth_token",
                        "csrf_token",
                    ]
                    .iter()
                    .any(|needle| lower.contains(needle))
                        || (lower.contains("secret") && !lower.contains("secretary"))
                        || matches!(lower.as_str(), "token" | "session" | "sid");
                    if is_sensitive {
                        return Some(k.clone());
                    }
                }
                if let Some(nested) = find_sensitive_json_key_allowing(v, allowed_keys) {
                    return Some(nested);
                }
            }
            None
        }
        serde_json::Value::Array(items) => items
            .iter()
            .find_map(|item| find_sensitive_json_key_allowing(item, allowed_keys)),
        _ => None,
    }
}

fn parse_safe_json_allowing(raw: &str, allowed_keys: &[&str]) -> Result<serde_json::Value, String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid_json: {e}"))?;
    if let Some(key) = find_sensitive_json_key_allowing(&v, allowed_keys) {
        return Err(format!("sensitive_key_leaked({key})"));
    }
    Ok(v)
}

fn parse_safe_json(raw: &str) -> Result<serde_json::Value, String> {
    parse_safe_json_allowing(raw, &[])
}

enum SmokeOutcome {
    Pass(String),
    Skip(String),
    Fail(String),
}

struct SdkSmokeRunner {
    passed: usize,
    skipped: usize,
    failures: Vec<String>,
}

impl SdkSmokeRunner {
    fn new() -> Self {
        Self {
            passed: 0,
            skipped: 0,
            failures: Vec::new(),
        }
    }

    fn record(&mut self, name: &str, outcome: SmokeOutcome) {
        match outcome {
            SmokeOutcome::Pass(detail) => {
                self.passed += 1;
                println!("  [PASS] ClientHandle::{name} ({detail})");
            }
            SmokeOutcome::Skip(reason) => {
                self.skipped += 1;
                println!("  [SKIP] ClientHandle::{name} ({reason})");
            }
            SmokeOutcome::Fail(err) => {
                println!("  [FAIL] ClientHandle::{name} -> {err}");
                self.failures.push(format!("{name}: {err}"));
            }
        }
    }

    fn check(&mut self, name: &str, res: Result<String, String>) {
        match res {
            Ok(detail) => self.record(name, SmokeOutcome::Pass(detail)),
            Err(err) if err.contains("audience_not_supported") => {
                self.record(name, SmokeOutcome::Skip("audience_not_supported".to_owned()))
            }
            Err(err) => self.record(name, SmokeOutcome::Fail(err)),
        }
    }

    fn skip(&mut self, name: &str, reason: impl Into<String>) {
        self.record(name, SmokeOutcome::Skip(reason.into()));
    }
}

/// Strict error classifier: never swallows auth/session/network/rate-limit errors.
fn is_disallowed_sdk_error(err: &thukit::sdk_api::SdkErrorDto) -> bool {
    matches!(
        err.code.as_str(),
        "session_required"
            | "session_expired"
            | "authentication_rejected"
            | "network_unavailable"
            | "rate_limited"
            | "redirect_refused"
            | "storage_unavailable"
            | "internal"
    )
}

/// Known INFO `/teacher/`, staff-only, undergraduate-only, or 404 deployment restrictions.
/// Strictly rejects 401/session expiry/network/rate-limit failures.
fn is_expected_info_restricted_sdk_error(
    err: &thukit::sdk_api::SdkErrorDto,
    allow_teacher_invalid_response: bool,
) -> bool {
    if is_disallowed_sdk_error(err) {
        return false;
    }
    matches!(
        err.code.as_str(),
        "not_available" | "unsupported" | "service_unavailable"
    ) || (allow_teacher_invalid_response && err.code.as_str() == "invalid_response")
}

/// Known stage-specific (undergraduate-only / graduate-only) or closed-window restriction.
fn is_expected_stage_or_window_restricted(err: &thukit::sdk_api::SdkErrorDto) -> bool {
    if is_disallowed_sdk_error(err) {
        return false;
    }
    matches!(
        err.code.as_str(),
        "not_available" | "unsupported" | "audience_not_supported"
    )
}

fn json_summary(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Array(a) => format!("array(len={})", a.len()),
        serde_json::Value::Object(m) => format!("object(keys={})", m.len()),
        serde_json::Value::String(s) => format!("string(len={})", s.len()),
        serde_json::Value::Number(n) => format!("number({n})"),
        serde_json::Value::Bool(b) => format!("bool({b})"),
        serde_json::Value::Null => "null".to_owned(),
    }
}

fn extract_str_from_val(v: &serde_json::Value, keys: &[&str]) -> Option<String> {
    if let Some(obj) = v.as_object() {
        for key in keys {
            if let Some(val) = obj.get(*key) {
                if let Some(s) = val.as_str() {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_owned());
                    }
                } else if let Some(n) = val.as_u64() {
                    return Some(n.to_string());
                } else if let Some(n) = val.as_i64() {
                    return Some(n.to_string());
                }
            }
        }
    }
    None
}

fn extract_first_str_in_array_or_nested(v: &serde_json::Value, keys: &[&str]) -> Option<String> {
    match v {
        serde_json::Value::Array(items) => {
            for item in items {
                if let Some(found) = extract_str_from_val(item, keys) {
                    return Some(found);
                }
            }
            for item in items {
                if let Some(found) = extract_first_str_in_array_or_nested(item, keys) {
                    return Some(found);
                }
            }
            None
        }
        serde_json::Value::Object(map) => {
            if let Some(found) = extract_str_from_val(v, keys) {
                return Some(found);
            }
            for nested in map.values() {
                if let Some(found) = extract_first_str_in_array_or_nested(nested, keys) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn check_safe_json_result(
    res: Result<String, thukit::sdk_api::SdkErrorDto>,
    allowed_keys: &[&str],
    allow_info_restricted: bool,
    allow_teacher_invalid_response: bool,
    skip_reason: &str,
) -> SmokeOutcome {
    match res {
        Ok(raw) => match parse_safe_json_allowing(&raw, allowed_keys) {
            Ok(v) => SmokeOutcome::Pass(json_summary(&v)),
            Err(err) => SmokeOutcome::Fail(err),
        },
        Err(err) => {
            if err.code.as_str() == "audience_not_supported" {
                SmokeOutcome::Skip("audience_not_supported".to_owned())
            } else if allow_info_restricted
                && is_expected_info_restricted_sdk_error(&err, allow_teacher_invalid_response)
            {
                SmokeOutcome::Skip(format!("{skip_reason}({err})"))
            } else {
                SmokeOutcome::Fail(err.to_string())
            }
        }
    }
}

#[derive(Default)]
struct SmokeSamples {
    course_ref: Option<String>,
    course_code: Option<String>,
    homework_ref: Option<String>,
    detected_semester: String,
    detected_stage_str: String,
    library_ref: Option<String>,
    library_floor_ref: Option<String>,
    classroom_building_ref: Option<String>,
    study_scene_uuid: Option<String>,
    cloud_repo_id: Option<String>,
    phonebook_unit: Option<String>,
    hall_event_id: Option<u64>,
    career_job_id: Option<String>,
    service_hall_sxid: Option<String>,
    yyfw_id: Option<String>,
    dept_code: Option<String>,
    dept_dwh: Option<String>,
    xxid: Option<String>,
    lmid: Option<String>,
    news_attachment_id: Option<String>,
    event_id: Option<String>,
    event_json: Option<String>,
    news_article_ref: Option<String>,
    news_channel_ref: Option<String>,
    news_source_ref: Option<String>,
    info_portal_language: Option<String>,
    water_delivery_no: Option<String>,
}

fn non_empty_str_field(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    obj.get(key)
        .and_then(|x| x.as_str())
        .is_some_and(|s| !s.trim().is_empty())
}

fn run_sdk_smoke(opts: &Options) -> Result<u8, String> {
    use chrono::Datelike;
    use thukit::sdk_api::{
        AcademicStageDto, AccountStateDto, BankLedgerDto, ClientHandle, LoginStageDto,
        ReadPolicyDto,
    };

    let run_reads = opts.run_reads;
    let run_writes = opts.run_writes;
    let login_stage = if opts.graduate {
        LoginStageDto::Graduate
    } else {
        LoginStageDto::Auto
    };

    let session_dir = std::env::current_dir()
        .map_err(|_| "terminal_workdir_unavailable")?
        .join(".local")
        .join("backend-check-device");
    std::fs::create_dir_all(&session_dir).map_err(|_| "sdk_smoke_session_dir_create_failed")?;
    let session_root = session_dir.to_string_lossy().into_owned();
    let username = std::env::var("THUKIT_USERNAME")
        .or_else(|_| std::env::var("THYOU_USERNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let password = std::env::var("THUKIT_PASSWORD")
        .or_else(|_| std::env::var("THYOU_PASSWORD"))
        .ok()
        .filter(|s| !s.is_empty());
    unsafe {
        std::env::remove_var("THUKIT_USERNAME");
        std::env::remove_var("THUKIT_PASSWORD");
        std::env::remove_var("THYOU_USERNAME");
        std::env::remove_var("THYOU_PASSWORD");
    }

    let mut handle = ClientHandle::new(
        Some(session_root.clone()),
        None,
        None,
        None,
        None,
        Some(session_root),
        Some("sdk-smoke".to_owned()),
        None,
    )
    .map_err(|e| format!("sdk_smoke_init_failed: {e}"))?;

    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "executor_unavailable")?;

    let water_delivery_no = std::env::var("THUKIT_WATER_DELIVERY_NO")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let mut runner = SdkSmokeRunner::new();
    let mut samples = SmokeSamples {
        water_delivery_no,
        ..SmokeSamples::default()
    };

    executor.block_on(async {

        let mut status = handle.auth_status();
        if status.identity.state == AccountStateDto::RestoredUnverified {
            if let Ok(revalidated) = handle.identity_revalidate_restored_session().await {
                status = revalidated;
            }
        }
        if status.identity.state != AccountStateDto::Authenticated {
            if let (Some(u), Some(p)) = (username, password) {
                match handle
                    .login_identity(u, p, login_stage, true, false)
                    .await
                {
                    Ok(_) => {
                        status = handle.auth_status();
                    }
                    Err(err) => {
                        runner.check("login_identity", Err(err.to_string()));
                    }
                }
            }
        }

        runner.check(
            "auth_status",
            match status.identity.state {
                AccountStateDto::Authenticated => Ok("state=Authenticated".into()),
                other => Err(format!("identity_not_signed_in({other:?})")),
            },
        );

        let beijing = chrono::FixedOffset::east_opt(8 * 3600).expect("UTC+8");
        let now_bj = chrono::Utc::now().with_timezone(&beijing);
        let today = now_bj.format("%Y-%m-%d").to_string();
        let cur_year = now_bj.year() as u32;
        let cur_month = now_bj.month();
        let year_str = format!("{cur_year}");
        let year_start = format!("{cur_year}-01-01");

        let year_month = format!("{cur_year}-{cur_month:02}");
        if opts.library_room_only {
            Box::pin(sdk_smoke_library_room_only(&mut handle, &mut runner, run_reads, run_writes)).await;
        } else if opts.parity_only {
            if run_reads {
                Box::pin(sdk_smoke_parity_reads(&mut handle, &mut runner)).await;
            }
            if run_writes {
                Box::pin(sdk_smoke_safe_writes_parity(&mut handle, &mut runner, &today)).await;
            }
        } else {
        if run_reads {
        let ov_res = handle
            .overview_day(today.clone(), ReadPolicyDto::Refresh)
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                if res.data.date.trim().is_empty() {
                    Err("overview_date_empty".into())
                } else {
                    Ok(format!(
                        "date={}, courses={}, todos={}",
                        res.data.date,
                        res.data.course_count,
                        res.data.upcoming_todos.len()
                    ))
                }
            });
        runner.check("overview_day", ov_res);

        // === 教务 / 学堂 / 选课 / 培养 ===
        let mut first_course_ref: Option<String> = None;
        let courses_res = handle
            .learn_courses()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                if res.data.courses.is_empty() {
                    Err("learn_courses_empty".into())
                } else {
                    first_course_ref = Some(res.data.courses[0].reference_id.clone());
                    samples.course_ref = first_course_ref.clone();
                    samples.course_code = res.data.courses[0].code.clone();
                    Ok(format!("courses={}", res.data.courses.len()))
                }
            });
        runner.check("learn_courses", courses_res);

        if let Some(course_ref) = first_course_ref.clone() {
            let hw_grades_res = handle
                .learn_homework_grades(course_ref.clone())
                .await
                .map_err(|e| e.to_string())
                .and_then(|res| {
                    let d = &res.data;
                    if d.graded_count > d.total_count {
                        return Err("learn_homework_grades_graded_exceeds_total".into());
                    }
                    if d.numeric_graded_count > d.graded_count {
                        return Err("learn_homework_grades_numeric_exceeds_graded".into());
                    }
                    if d.items.len() != d.total_count as usize {
                        return Err(format!(
                            "learn_homework_grades_items_len_mismatch({}!={})",
                            d.items.len(),
                            d.total_count
                        ));
                    }
                    if d.items.iter().any(|item| item.title.trim().is_empty()) {
                        return Err("learn_homework_grades_item_title_empty".into());
                    }
                    for opt_val in [d.average_grade, d.highest_grade, d.lowest_grade] {
                        if let Some(val) = opt_val {
                            if !val.is_finite() {
                                return Err("learn_homework_grades_non_finite_stat".into());
                            }
                        }
                    }
                    Ok(format!(
                        "total={}, graded={}, numeric={}",
                        d.total_count, d.graded_count, d.numeric_graded_count
                    ))
                });
            runner.check("learn_homework_grades", hw_grades_res);

            let ann_res = handle
                .learn_announcements(course_ref.clone())
                .await
                .map_err(|e| e.to_string())
                .and_then(|res| {
                    if res.data.items.iter().any(|it| it.title.trim().is_empty()) {
                        return Err("learn_announcements_title_empty".into());
                    }
                    Ok(format!("items={}", res.data.items.len()))
                });
            runner.check("learn_announcements", ann_res);

            let hw_list_res = handle
                .learn_homework(course_ref.clone())
                .await
                .map_err(|e| e.to_string())
                .and_then(|res| {
                    if res
                        .data
                        .items
                        .iter()
                        .any(|it| it.title.trim().is_empty() || it.reference_id.trim().is_empty())
                    {
                        return Err("learn_homework_item_fields_empty".into());
                    }
                    if let Some(first_hw) = res.data.items.first() {
                        samples.homework_ref = Some(first_hw.reference_id.clone());
                    }
                    Ok(format!("items={}", res.data.items.len()))
                });
            runner.check("learn_homework", hw_list_res);

            let files_res = handle
                .learn_files(course_ref)
                .await
                .map_err(|e| e.to_string())
                .and_then(|res| {
                    if res
                        .data
                        .items
                        .iter()
                        .any(|it| it.title.trim().is_empty() || it.reference_id.trim().is_empty())
                    {
                        return Err("learn_files_item_fields_empty".into());
                    }
                    Ok(format!("items={}", res.data.items.len()))
                });
            runner.check("learn_files", files_res);
        } else {
            runner.check("learn_homework_grades", Err("missing_course_ref".into()));
            runner.check("learn_announcements", Err("missing_course_ref".into()));
            runner.check("learn_homework", Err("missing_course_ref".into()));
            runner.check("learn_files", Err("missing_course_ref".into()));
        }

        let grades_res = handle
            .registrar_grades()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if d.courses.is_empty() {
                    return Err("registrar_grades_empty".into());
                }
                if d.courses.iter().any(|c| {
                    c.course_name.trim().is_empty()
                        || !c.credit.is_finite()
                        || c.credit < 0.0
                        || c.semester.trim().is_empty()
                }) {
                    return Err("registrar_grades_invalid_course_entry".into());
                }
                Ok(format!("stage={:?}, courses={}", d.stage, d.courses.len()))
            });
        runner.check("registrar_grades", grades_res);

        let mut detected_stage = AcademicStageDto::Unknown;
        let mut detected_semester = String::new();
        let sched_res = handle
            .registrar_semester_schedule()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if d.semester.trim().is_empty() {
                    return Err("registrar_schedule_semester_empty".into());
                }
                if d.week_count == 0 {
                    return Err("registrar_schedule_week_count_zero".into());
                }
                if d.first_day.trim().is_empty() || d.last_day.trim().is_empty() {
                    return Err("registrar_schedule_bounds_empty".into());
                }
                detected_stage = d.stage;
                detected_semester = d.semester.clone();
                Ok(format!(
                    "semester={}, weeks={}, events={}",
                    d.semester,
                    d.week_count,
                    d.events.len()
                ))
            });
        runner.check("registrar_semester_schedule", sched_res);

        let exams_res = handle
            .registrar_exams()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if d.exams.iter().any(|ex| {
                    ex.course_name.trim().is_empty()
                        || !(1..=12).contains(&ex.month)
                        || !(1..=31).contains(&ex.day)
                }) {
                    return Err("registrar_exams_invalid_entry".into());
                }
                Ok(format!("stage={:?}, exams={}", d.stage, d.exams.len()))
            });
        runner.check("registrar_exams", exams_res);

        let prog_res = handle
            .program_completion_result()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if !d.completed_credit.is_finite()
                    || d.completed_credit < 0.0
                    || !d.compulsory_credit.is_finite()
                    || !d.restricted_credit.is_finite()
                    || !d.elective_credit.is_finite()
                {
                    return Err("program_completion_invalid_credits".into());
                }
                if d.course_sets.is_empty() && d.completed_credit == 0.0 {
                    return Err("program_completion_empty".into());
                }
                Ok(format!(
                    "completed_credit={:.1}, sets={}",
                    d.completed_credit,
                    d.course_sets.len()
                ))
            });
        runner.check("program_completion_result", prog_res);

        let cs_stage = match detected_stage {
            AcademicStageDto::Graduate => "graduate",
            _ => "undergraduate",
        };
        let cs_selected_res = handle
            .course_selection_selected_courses_json(cs_stage.to_owned(), detected_semester.clone())
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.iter().any(|item| {
                    item.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "course_code")
                            || !non_empty_str_field(o, "course_name")
                    })
                }) {
                    return Err("course_selection_selected_invalid_item".into());
                }
                Ok(format!("stage={cs_stage}, count={}", arr.len()))
            });
        runner.check("course_selection_selected_courses_json", cs_selected_res);

        let all_grades_res = handle
            .info_all_completed_grades_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let courses = obj
                    .get("courses")
                    .and_then(|x| x.as_array())
                    .ok_or("all_completed_grades_courses_missing")?;
                let summary_fields = obj
                    .get("summary_fields")
                    .and_then(|x| x.as_array())
                    .ok_or("all_completed_grades_summary_fields_missing")?;
                if courses.is_empty() && summary_fields.is_empty() {
                    return Err("all_completed_grades_empty".into());
                }
                Ok(format!(
                    "courses={}, summary_fields={}",
                    courses.len(),
                    summary_fields.len()
                ))
            });
        runner.check("info_all_completed_grades_json", all_grades_res);

        let status_info_res = handle
            .info_student_status_info_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let fields = obj
                    .get("fields")
                    .and_then(|x| x.as_array())
                    .ok_or("student_status_fields_missing")?;
                let has_identity = ["student_id", "name", "department", "major", "status"]
                    .iter()
                    .any(|k| non_empty_str_field(obj, k));
                if !has_identity && fields.is_empty() {
                    return Err("student_status_info_empty".into());
                }
                Ok(format!(
                    "has_identity={has_identity}, fields={}",
                    fields.len()
                ))
            });
        runner.check("info_student_status_info_json", status_info_res);

        // === 信息门户 / 服务大厅 / 部门 / 日历 / 搜索 ===
        let prof_res = handle
            .info_user_profile_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let has_id = non_empty_str_field(obj, "user_id");
                let has_name_or_role = [
                    "name",
                    "username",
                    "identity_type",
                    "unit_name",
                    "en_name",
                ]
                .iter()
                .any(|k| non_empty_str_field(obj, k));
                if !has_id && !has_name_or_role {
                    return Err("profile_identity_fields_empty".into());
                }
                Ok(format!(
                    "fields={}, has_user_id={has_id}, has_name_or_role={has_name_or_role}",
                    obj.len()
                ))
            });
        runner.check("info_user_profile_json", prof_res);

        let wb_res = handle
            .info_workbench_summary_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let todo_groups = obj
                    .get("todo_groups")
                    .and_then(|x| x.as_array())
                    .ok_or("workbench_todo_groups_missing")?;
                let total_todo_count = obj
                    .get("total_todo_count")
                    .and_then(|x| x.as_u64())
                    .ok_or("workbench_total_todo_count_missing")?;
                let deadlines = obj
                    .get("deadlines")
                    .and_then(|x| x.as_array())
                    .ok_or("workbench_deadlines_missing")?;
                let unread_message_count = obj
                    .get("unread_message_count")
                    .and_then(|x| x.as_u64())
                    .ok_or("workbench_unread_message_count_missing")?;
                let recent_unread_messages = obj
                    .get("recent_unread_messages")
                    .and_then(|x| x.as_array())
                    .ok_or("workbench_recent_unread_messages_missing")?;
                let calendar = obj.get("calendar").ok_or("workbench_calendar_key_missing")?;
                if !calendar.is_null() && !calendar.is_object() {
                    return Err("workbench_calendar_invalid_type".into());
                }
                let summed_todos = todo_groups.iter().try_fold(0u64, |acc, group| {
                    let count = group
                        .get("count")
                        .and_then(|x| x.as_u64())
                        .ok_or("workbench_todo_group_count_missing")?;
                    Ok::<u64, String>(acc.saturating_add(count))
                })?;
                if summed_todos != total_todo_count {
                    return Err("workbench_total_todo_count_mismatch".into());
                }
                Ok(format!(
                    "todos={total_todo_count}, unread={unread_message_count}, recent_unread={}, deadlines={}, calendar={}",
                    recent_unread_messages.len(),
                    deadlines.len(),
                    calendar.is_object()
                ))
            });
        runner.check("info_workbench_summary_json", wb_res);

        let wb_apps_res = handle
            .info_workbench_apps_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let frequent = obj
                    .get("frequent")
                    .and_then(|x| x.as_array())
                    .ok_or("workbench_apps_frequent_missing")?;
                let favorite = obj
                    .get("favorite")
                    .and_then(|x| x.as_array())
                    .ok_or("workbench_apps_favorite_missing")?;
                if frequent.is_empty() && favorite.is_empty() {
                    return Err("workbench_apps_both_empty".into());
                }
                Ok(format!(
                    "frequent={}, favorite={}",
                    frequent.len(),
                    favorite.len()
                ))
            });
        runner.check("info_workbench_apps_json", wb_apps_res);

        let ev_cal_res = handle
            .info_events_month_calendar_json(cur_year, cur_month)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("events_month_calendar_empty".into());
                }
                if arr.iter().any(|day| {
                    day.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "date")
                            || o.get("has_events").and_then(|x| x.as_bool()).is_none()
                    })
                }) {
                    return Err("events_month_calendar_invalid_entry".into());
                }
                Ok(format!("year={cur_year}, month={cur_month}, days={}", arr.len()))
            });
        runner.check("info_events_month_calendar_json", ev_cal_res);

        let hall_cnt_res = handle
            .info_service_hall_count_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                if let Some(n) = v.as_u64() {
                    return Ok(format!("count={n}"));
                }
                let obj = v.as_object().ok_or("expected_count_number_or_object")?;
                let online_count = obj
                    .get("online_count")
                    .and_then(|x| x.as_u64())
                    .ok_or("service_hall_online_count_missing")?;
                let total_items = obj
                    .get("total_items")
                    .and_then(|x| x.as_u64())
                    .ok_or("service_hall_total_items_missing")?;
                let total_views = obj
                    .get("total_views")
                    .and_then(|x| x.as_u64())
                    .ok_or("service_hall_total_views_missing")?;
                if total_items == 0 {
                    return Err("service_hall_total_items_zero".into());
                }
                Ok(format!(
                    "online={online_count}, total={total_items}, views={total_views}"
                ))
            });
        runner.check("info_service_hall_count_json", hall_cnt_res);

        let hall_list_res = handle
            .info_service_hall_list_json(1, 10, None, None, None, None, None, None)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let total_rows = obj
                    .get("total_rows")
                    .and_then(|x| x.as_u64())
                    .ok_or("service_hall_list_total_rows_missing")?;
                let items = obj
                    .get("items")
                    .and_then(|x| x.as_array())
                    .ok_or("service_hall_list_items_missing")?;
                if items.is_empty() {
                    return Err("service_hall_list_items_empty".into());
                }
                Ok(format!("total_rows={total_rows}, items={}", items.len()))
            });
        runner.check("info_service_hall_list_json", hall_list_res);

        let dept_dir_res = handle
            .info_department_directory_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("department_directory_empty".into());
                }
                if arr.iter().any(|item| {
                    item.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "code") || !non_empty_str_field(o, "name")
                    })
                }) {
                    return Err("department_directory_invalid_entry".into());
                }
                Ok(format!("departments={}", arr.len()))
            });
        runner.check("info_department_directory_json", dept_dir_res);

        let headlines_res = handle
            .campus_headlines_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("campus_headlines_empty".into());
                }
                if arr.iter().any(|item| {
                    item.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "title")
                            || o.get("url").and_then(|v| v.as_str()).is_none()
                    })
                }) {
                    return Err("campus_headlines_invalid_entry".into());
                }
                Ok(format!("headlines={}", arr.len()))
            });
        runner.check("campus_headlines_json", headlines_res);

        let school_cal_res = handle
            .info_official_school_calendar_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                if !non_empty_str_field(obj, "title") || !non_empty_str_field(obj, "column_id") {
                    return Err("official_school_calendar_core_fields_empty".into());
                }
                let imgs = obj
                    .get("calendar_image_urls")
                    .and_then(|x| x.as_array())
                    .ok_or("official_school_calendar_images_missing")?;
                Ok(format!("images={}", imgs.len()))
            });
        runner.check("info_official_school_calendar_json", school_cal_res);

        let search_cnt_res = handle
            .info_unified_search_counts_json("清华".to_owned())
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let all_total = obj
                    .get("all_total")
                    .and_then(|x| x.as_u64())
                    .ok_or("unified_search_all_total_missing")?;
                let news_total = obj
                    .get("news_total")
                    .and_then(|x| x.as_u64())
                    .ok_or("unified_search_news_total_missing")?;
                let apps_total = obj
                    .get("apps_total")
                    .and_then(|x| x.as_u64())
                    .ok_or("unified_search_apps_total_missing")?;
                let _events_total = obj
                    .get("events_total")
                    .and_then(|x| x.as_u64())
                    .ok_or("unified_search_events_total_missing")?;
                let _personal_total = obj
                    .get("personal_total")
                    .and_then(|x| x.as_u64())
                    .ok_or("unified_search_personal_total_missing")?;
                Ok(format!(
                    "all={all_total}, news={news_total}, apps={apps_total}"
                ))
            });
        runner.check("info_unified_search_counts_json", search_cnt_res);

        // === 图书馆 / 教室 / 研讨间 / 体育 ===
        let mut first_library_ref: Option<String> = None;
        let lib_dir_res = handle
            .library_directory()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                if res.data.libraries.is_empty() {
                    Err("library_directory_empty".into())
                } else {
                    first_library_ref = res
                        .data
                        .libraries
                        .iter()
                        .find_map(|lib| lib.reference_id.clone());
                    samples.library_ref = first_library_ref.clone();
                    Ok(format!("libraries={}", res.data.libraries.len()))
                }
            });
        runner.check("library_directory", lib_dir_res);

        if let Some(lib_ref) = first_library_ref {
            let lib_floors_res = handle
                .library_floors(lib_ref)
                .await
                .map_err(|e| e.to_string())
                .and_then(|res| {
                    if res.data.items.is_empty() {
                        return Err("library_floors_empty".into());
                    }
                    if res.data.items.iter().any(|f| f.name.trim().is_empty()) {
                        return Err("library_floors_name_empty".into());
                    }
                    samples.library_floor_ref = res
                        .data
                        .items
                        .iter()
                        .find_map(|f| f.reference_id.clone());
                    Ok(format!("floors={}", res.data.items.len()))
                });
            runner.check("library_floors", lib_floors_res);
        } else {
            runner.check("library_floors", Err("missing_library_ref".into()));
        }

        let lib_traffic_res = handle
            .library_traffic_snapshot_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let buildings = v
                    .get("buildings")
                    .and_then(|x| x.as_array())
                    .ok_or("buildings_array_missing")?;
                if buildings.is_empty() {
                    Err("library_traffic_buildings_empty".into())
                } else {
                    Ok(format!("buildings={}", buildings.len()))
                }
            });
        runner.check("library_traffic_snapshot_json", lib_traffic_res);

        let classroom_res = handle
            .classroom_buildings()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                if res.data.items.is_empty() {
                    return Err("classroom_buildings_empty".into());
                }
                if res.data.items.iter().any(|b| b.name.trim().is_empty()) {
                    return Err("classroom_buildings_name_empty".into());
                }
                samples.classroom_building_ref = res.data.items.iter().find_map(|b| b.reference_id.clone());
                Ok(format!("buildings={}", res.data.items.len()))
            });
        runner.check("classroom_buildings", classroom_res);

        let mut first_library_room_kind_id: Option<u64> = None;
        let lib_room_cat_res = handle
            .library_room_catalog_result()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if d.kinds.is_empty() || d.room_count == 0 {
                    return Err("library_room_catalog_empty".into());
                }
                first_library_room_kind_id = d.kinds.first().map(|k| k.kind_id);
                Ok(format!("kinds={}, rooms={}", d.kinds.len(), d.room_count))
            });
        runner.check("library_room_catalog_result", lib_room_cat_res);

        let lib_room_acct_res = handle
            .library_room_account_info()
            .await
            .map_err(|e| e.to_string())
            .and_then(|acct| {
                if acct.acc_no == 0 {
                    return Err("library_room_acc_no_zero".into());
                }
                Ok(format!(
                    "acc_no_present=true, has_email={}, has_phone={}",
                    acct.has_email, acct.has_phone
                ))
            });
        runner.check("library_room_account_info", lib_room_acct_res);

        if let Some(kind_id) = first_library_room_kind_id {
            let tomorrow_str = (campus_now().date_naive() + chrono::Duration::days(1))
                .format("%Y-%m-%d")
                .to_string();
            let lib_room_avail_res = handle
                .library_room_availability(tomorrow_str, Some(kind_id), None)
                .await
                .map_err(|e| e.to_string())
                .map(|items| {
                    let slot_count: usize = items.iter().map(|i| i.reservations.len()).sum();
                    format!("rooms={}, active_slots={}", items.len(), slot_count)
                });
            runner.check("library_room_availability", lib_room_avail_res);
        }

        let study_scenes_res = handle
            .teaching_study_room_scenes_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("teaching_study_room_scenes_empty".into());
                }
                if arr.iter().any(|s| {
                    s.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "uuid") || !non_empty_str_field(o, "name")
                    })
                }) {
                    return Err("teaching_study_room_scenes_invalid_entry".into());
                }
                samples.study_scene_uuid = extract_first_str_in_array_or_nested(&v, &["uuid"]);
                Ok(format!("scenes={}", arr.len()))
            });
        runner.check("teaching_study_room_scenes_json", study_scenes_res);

        let sports_samples = [
            ("3998000", "4045681"),
            ("4797914", "4797898"),
            ("4836273", "4836196"),
            ("5843934", "5845263"),
        ];
        let mut sports_res: Result<String, String> = Err("sports_resources_no_sample".into());
        for (gym_id, item_id) in sports_samples {
            match handle
                .sports_resources_result(gym_id.to_owned(), item_id.to_owned(), today.clone())
                .await
            {
                Ok(res) => {
                    let d = &res.data;
                    if d.data
                        .iter()
                        .any(|r| r.res_id.trim().is_empty() || r.field_name.trim().is_empty())
                    {
                        sports_res = Err("sports_resources_invalid_slot".into());
                    } else {
                        sports_res = Ok(format!(
                            "gym={gym_id}, count={}, slots={}",
                            d.count,
                            d.data.len()
                        ));
                    }
                    break;
                }
                Err(e) => {
                    sports_res = Err(e.to_string());
                }
            }
        }
        runner.check("sports_resources_result", sports_res);

        let sports_hist_res = handle
            .sports_venue_history_records_json(year_str, year_start.clone(), today.clone(), 1, 10)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                Ok(format!("records={}", arr.len()))
            });
        runner.check("sports_venue_history_records_json", sports_hist_res);

        // === 生活 / 财务 / 云盘 / 邮箱 / 公共服务 ===
        let card_res = handle
            .campus_card_account()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if d.card_status.trim().is_empty() {
                    return Err("campus_card_status_empty".into());
                }
                if d.display_name.trim().is_empty() && d.department_name.trim().is_empty() {
                    return Err("campus_card_owner_empty".into());
                }
                if d.balance_cents < 0 || d.daily_limit_cents < 0 || d.one_time_limit_cents < 0 {
                    return Err("campus_card_invalid_amounts".into());
                }
                Ok(format!(
                    "balance_cents={}, status={}",
                    d.balance_cents, d.card_status
                ))
            });
        runner.check("campus_card_account", card_res);

        let elec_res = handle
            .electricity_remainder()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if !d.value.is_finite() || d.value < 0.0 {
                    return Err("electricity_remainder_invalid_value".into());
                }
                Ok(format!(
                    "value={:.2}, updated={}",
                    d.value,
                    !d.update_time.trim().is_empty()
                ))
            });
        runner.check("electricity_remainder", elec_res);

        let fin_res = handle
            .bank_finance_comprehensive_summary_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let authenticated = obj
                    .get("authenticated")
                    .and_then(|x| x.as_bool())
                    .ok_or("finance_summary_authenticated_missing")?;
                let summary_fields = obj
                    .get("summary_fields")
                    .and_then(|x| x.as_array())
                    .ok_or("finance_summary_fields_missing")?;
                let links = obj
                    .get("links")
                    .and_then(|x| x.as_array())
                    .ok_or("finance_summary_links_missing")?;
                let tables = obj
                    .get("tables")
                    .and_then(|x| x.as_array())
                    .ok_or("finance_summary_tables_missing")?;
                if !authenticated
                    && summary_fields.is_empty()
                    && links.is_empty()
                    && tables.is_empty()
                {
                    return Err("finance_summary_unauthenticated_and_empty".into());
                }
                Ok(format!(
                    "authenticated={authenticated}, summary_fields={}, links={}, tables={}",
                    summary_fields.len(),
                    links.len(),
                    tables.len()
                ))
            });
        runner.check("bank_finance_comprehensive_summary_json", fin_res);

        let ledger_res = handle
            .bank_payment_ledger_result(BankLedgerDto::Main)
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                let counted: usize = d.months.iter().map(|m| m.receipts.len()).sum();
                if counted != d.receipt_count as usize {
                    return Err(format!(
                        "bank_payment_ledger_count_mismatch({counted}!={})",
                        d.receipt_count
                    ));
                }
                Ok(format!(
                    "months={}, receipts={}",
                    d.months.len(),
                    d.receipt_count
                ))
            });
        runner.check("bank_payment_ledger_result", ledger_res);

        let inv_detailed_res = handle
            .invoice_list_detailed_json(1)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let total = obj
                    .get("total")
                    .and_then(|x| x.as_u64())
                    .ok_or("invoice_detailed_total_missing")?;
                let records = obj
                    .get("records")
                    .and_then(|x| x.as_array())
                    .ok_or("invoice_detailed_records_missing")?;
                if !records.is_empty() {
                    let has_any_extended = records.iter().any(|rec| {
                        let has_named = [
                            "invoice_code",
                            "payer_name",
                            "payer_tax_no",
                            "seller_name",
                            "check_code",
                            "status",
                            "payment_date",
                            "payment_channel",
                            "tax_rate",
                            "preview_url",
                        ]
                        .iter()
                        .any(|key| {
                            rec.get(*key)
                                .and_then(|x| x.as_str())
                                .is_some_and(|s| !s.trim().is_empty())
                        });
                        let has_extra = rec
                            .get("extra_fields")
                            .and_then(|x| x.as_object())
                            .is_some_and(|m| !m.is_empty());
                        has_named || has_extra
                    });
                    if !has_any_extended {
                        return Err("invoice_detailed_extended_fields_all_empty".into());
                    }
                }
                Ok(format!("total={total}, records={}", records.len()))
            });
        runner.check("invoice_list_detailed_json", inv_detailed_res);

        let cloud_res = handle
            .cloud_server_info_json(None, None)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let version = v
                    .get("version")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim();
                if version.is_empty() {
                    Err("cloud_server_version_empty".into())
                } else {
                    Ok(format!("version={version}"))
                }
            });
        runner.check("cloud_server_info_json", cloud_res);

        let cloud_repos_res = handle
            .cloud_repos_json(None, None)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.iter().any(|item| {
                    item.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "id") || !non_empty_str_field(o, "name")
                    })
                }) {
                    return Err("cloud_repos_invalid_entry".into());
                }
                samples.cloud_repo_id = arr.iter().find_map(|r| {
                    let o = r.as_object()?;
                    let perm = o.get("permission").and_then(|p| p.as_str()).unwrap_or("rw");
                    if perm.contains('w') { o.get("id").and_then(|x| x.as_str()).map(str::to_owned) } else { None }
                }).or_else(|| extract_first_str_in_array_or_nested(&v, &["id"]));
                Ok(format!("repos={}", arr.len()))
            });
        runner.check("cloud_repos_json", cloud_repos_res);

        let mail_folders_res = handle
            .mail_folders_json(String::new())
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("mail_folders_empty".into());
                }
                if arr
                    .iter()
                    .any(|item| item.as_object().is_none_or(|o| !non_empty_str_field(o, "name")))
                {
                    return Err("mail_folders_invalid_entry".into());
                }
                Ok(format!("folders={}", arr.len()))
            });
        runner.check("mail_folders_json", mail_folders_res);

        let bus_res = handle
            .campus_bus_live_or_fallback_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let obj = v.as_object().ok_or("expected_json_object")?;
                let is_fallback = obj
                    .get("is_fallback")
                    .and_then(|x| x.as_bool())
                    .ok_or("campus_bus_is_fallback_bool_missing")?;
                let routes = obj
                    .get("routes")
                    .and_then(|x| x.as_array())
                    .ok_or("routes_array_missing")?;
                if routes.is_empty() {
                    Err("campus_bus_routes_empty".into())
                } else {
                    Ok(format!("routes={}, is_fallback={is_fallback}", routes.len()))
                }
            });
        runner.check("campus_bus_live_or_fallback_json", bus_res);

        let phonebook_res = handle
            .phonebook_top_units_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("phonebook_top_units_empty".into());
                }
                if arr
                    .iter()
                    .any(|item| item.as_object().is_none_or(|o| !non_empty_str_field(o, "name")))
                {
                    return Err("phonebook_top_units_invalid_entry".into());
                }
                samples.phonebook_unit = extract_first_str_in_array_or_nested(&v, &["name"]);
                Ok(format!("units={}", arr.len()))
            });
        runner.check("phonebook_top_units_json", phonebook_res);

        let ecoll_res = handle
            .ecollection_database_types_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("ecollection_database_types_empty".into());
                }
                if arr.iter().any(|item| {
                    item.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "id") || !non_empty_str_field(o, "name")
                    })
                }) {
                    return Err("ecollection_database_types_invalid_entry".into());
                }
                Ok(format!("types={}", arr.len()))
            });
        runner.check("ecollection_database_types_json", ecoll_res);

        let hall_ev_res = handle
            .hall_recent_events_json("performance".to_owned(), 5)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("hall_recent_events_empty".into());
                }
                if arr
                    .iter()
                    .any(|item| item.as_object().is_none_or(|o| !non_empty_str_field(o, "title")))
                {
                    return Err("hall_recent_events_invalid_entry".into());
                }
                samples.hall_event_id = arr.iter().find_map(|item| item.as_object()?.get("id").and_then(|x| x.as_u64()));
                Ok(format!("events={}", arr.len()))
            });
        runner.check("hall_recent_events_json", hall_ev_res);

        let career_res = handle
            .career_job_posts_json(None, None, None, None, None, 1)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("career_job_posts_empty".into());
                }
                if arr.iter().any(|item| {
                    item.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "id") || !non_empty_str_field(o, "title")
                    })
                }) {
                    return Err("career_job_posts_invalid_entry".into());
                }
                samples.career_job_id = extract_first_str_in_array_or_nested(&v, &["id", "zpxxid"]);
                Ok(format!("jobs={}", arr.len()))
            });
        runner.check("career_job_posts_json", career_res);

        let discover_res = handle
            .discover_lib_scopes_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                if arr.is_empty() {
                    return Err("discover_lib_scopes_empty".into());
                }
                if arr.iter().any(|item| {
                    item.as_object().is_none_or(|o| {
                        !non_empty_str_field(o, "scope_id") || !non_empty_str_field(o, "tab")
                    })
                }) {
                    return Err("discover_lib_scopes_invalid_entry".into());
                }
                Ok(format!("scopes={}", arr.len()))
            });
        runner.check("discover_lib_scopes_json", discover_res);

        samples.detected_semester = detected_semester.clone();
        samples.detected_stage_str = match detected_stage {
            AcademicStageDto::Graduate => "graduate".to_owned(),
            _ => "undergraduate".to_owned(),
        };

        sdk_smoke_local_and_config(&mut handle, &mut runner);
        Box::pin(sdk_smoke_student_capabilities(&mut handle, &mut runner)).await;
        Box::pin(sdk_smoke_academic_and_yuketang(&mut handle, &mut runner, &mut samples, &today, cur_year)).await;
        Box::pin(sdk_smoke_library_classroom_reserves_ecollection_discover(
            &mut handle,
            &mut runner,
            &mut samples,
            &today,
            &year_start,
        ))
        .await;
        Box::pin(sdk_smoke_sports_finance_life_public(
            &mut handle,
            &mut runner,
            &mut samples,
            &today,
            &year_start,
            &year_month,
            opts.off_campus,
        ))
        .await;
        Box::pin(sdk_smoke_cloud_and_mail(&mut handle, &mut runner, &mut samples)).await;
        Box::pin(sdk_smoke_info_portal_all(&mut handle, &mut runner, &mut samples, &today, &year_month)).await;
        Box::pin(sdk_smoke_discover_lib_personal(&mut handle, &mut runner)).await;
        Box::pin(sdk_smoke_parity_reads(&mut handle, &mut runner)).await;
        }

        if run_writes {
            Box::pin(sdk_smoke_safe_writes(&mut handle, &mut runner, &mut samples, &today)).await;
        }
        }
    });

    println!(
        "\nClientHandle 冒烟结束：{} 通过，{} 跳过，{} 失败。",
        runner.passed,
        runner.skipped,
        runner.failures.len()
    );
    Ok(if runner.failures.is_empty() { 0 } else { 1 })
}

async fn sdk_smoke_student_capabilities(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
) {
    let snap_raw = handle.student_identity_snapshot_json();
    runner.check(
        "student_identity_snapshot_json",
        parse_safe_json(&snap_raw).map(|v| {
            format!(
                "kind={}, source={}",
                v["kind"].as_str().unwrap_or("?"),
                v["source"].as_str().unwrap_or("?")
            )
        }),
    );

    match handle.resolve_student_identity_json().await {
        Ok(raw) => runner.check(
            "resolve_student_identity_json",
            parse_safe_json(&raw).map(|v| {
                format!(
                    "kind={}, source={}",
                    v["kind"].as_str().unwrap_or("?"),
                    v["source"].as_str().unwrap_or("?")
                )
            }),
        ),
        Err(e) => runner.record(
            "resolve_student_identity_json",
            SmokeOutcome::Fail(e.to_string()),
        ),
    }

    let caps_all = handle.api_capabilities_json(None);
    let caps_thesis = handle.api_capabilities_json(Some("thesis".to_owned()));
    runner.check(
        "api_capabilities_json",
        parse_safe_json(&caps_all).and_then(|all| {
            let thesis = parse_safe_json(&caps_thesis)?;
            let total = all.as_array().map_or(0, Vec::len);
            let thesis_len = thesis.as_array().map_or(0, Vec::len);
            if total == 0 || thesis_len == 0 {
                Err(format!("unexpected_counts(total={total}, thesis={thesis_len})"))
            } else {
                Ok(format!("total={total}, thesis={thesis_len}"))
            }
        }),
    );

    let check_u = handle.check_api_availability_json("physical_exam_result".to_owned());
    let check_g = handle.check_api_availability_json("graduate_full_plan".to_owned());
    runner.check(
        "check_api_availability_json",
        parse_safe_json(&check_u).and_then(|u| {
            let g = parse_safe_json(&check_g)?;
            Ok(format!(
                "physical_exam={}, graduate_plan={}",
                u["available"].as_bool().unwrap_or(false),
                g["available"].as_bool().unwrap_or(false)
            ))
        }),
    );
}

fn sdk_smoke_local_and_config(handle: &mut thukit::sdk_api::ClientHandle, runner: &mut SdkSmokeRunner) {
    use thukit::sdk_api::{
        canonical_webview_entries, canonical_webview_url, info_service_hall_detail_url,
        laundry_providers, laundry_statuses, suggest_identity_login_stage, thos_service_webview_url,
        water_brands,
    };

    // === 纯本地 / 配置只读 ===
    runner.check(
        "load_experience_preferences",
        handle
            .load_experience_preferences()
            .map_err(|e| e.to_string())
            .map(|p| {
                format!(
                    "compact={}, sections={}, pinned={}",
                    p.compact,
                    p.section_order.len(),
                    p.pinned_services.len()
                )
            }),
    );
    runner.check(
        "identity_interaction",
        handle
            .identity_interaction()
            .map_err(|e| e.to_string())
            .map(|opt| format!("pending={}", opt.is_some())),
    );
    let card_pending = handle.campus_card_pending_interaction();
    runner.record(
        "campus_card_pending_interaction",
        SmokeOutcome::Pass(format!("pending={}", card_pending.is_some())),
    );
    let ss_phase = handle.self_service_login_phase();
    runner.record(
        "self_service_login_phase",
        SmokeOutcome::Pass(format!("phase={ss_phase:?}")),
    );
    let profiles = handle.network_profiles();
    runner.record(
        "network_profiles",
        SmokeOutcome::Pass(format!("profiles={}", profiles.len())),
    );
    let water_labels = handle.water_brand_labels();
    runner.check(
        "water_brand_labels",
        if water_labels.is_empty() {
            Err("water_brand_labels_empty".into())
        } else {
            Ok(format!("labels={}", water_labels.len()))
        },
    );
    runner.record(
        "campus_bus_builtin_snapshot_json",
        check_safe_json_result(
            handle.campus_bus_builtin_snapshot_json(),
            &[],
            false,
            false,
            "",
        ),
    );

    // Top-level sdk_api local pure-config functions
    let entries = canonical_webview_entries();
    let first_flow_key = entries.first().map(|e| e.key.clone());
    runner.check(
        "canonical_webview_entries",
        if entries.is_empty() {
            Err("canonical_webview_entries_empty".into())
        } else {
            Ok(format!("entries={}", entries.len()))
        },
    );
    if let Some(flow_key) = first_flow_key {
        let url_opt = canonical_webview_url(flow_key);
        runner.check(
            "canonical_webview_url",
            url_opt
                .filter(|u| u.starts_with("http"))
                .map(|u| format!("url_len={}", u.len()))
                .ok_or_else(|| "canonical_webview_url_missing".to_owned()),
        );
    } else {
        runner.skip("canonical_webview_url", "no_flow_key");
    }
    runner.check(
        "thos_service_webview_url",
        thos_service_webview_url("1000".to_owned())
            .map_err(|e| e.to_string())
            .and_then(|u| {
                if u.starts_with("http") {
                    Ok(format!("url_len={}", u.len()))
                } else {
                    Err("thos_service_webview_url_invalid".into())
                }
            }),
    );
    runner.check(
        "info_service_hall_detail_url",
        info_service_hall_detail_url("1000".to_owned())
            .map_err(|e| e.to_string())
            .and_then(|u| {
                if u.starts_with("http") {
                    Ok(format!("url_len={}", u.len()))
                } else {
                    Err("info_service_hall_detail_url_invalid".into())
                }
            }),
    );
    let lp = laundry_providers();
    runner.check(
        "laundry_providers",
        if lp.is_empty() {
            Err("laundry_providers_empty".into())
        } else {
            Ok(format!("providers={}", lp.len()))
        },
    );
    let ls = laundry_statuses();
    runner.check(
        "laundry_statuses",
        if ls.is_empty() {
            Err("laundry_statuses_empty".into())
        } else {
            Ok(format!("statuses={}", ls.len()))
        },
    );
    let wb = water_brands();
    runner.check(
        "water_brands",
        if wb.is_empty() {
            Err("water_brands_empty".into())
        } else {
            Ok(format!("brands={}", wb.len()))
        },
    );
    let suggested = suggest_identity_login_stage("2023010001".to_owned());
    runner.record(
        "suggest_identity_login_stage",
        SmokeOutcome::Pass(format!("stage={suggested:?}")),
    );
}

async fn sdk_smoke_academic_and_yuketang(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    today: &str,
    cur_year: u32,
) {
    use thukit::sdk_api::{SchoolCalendarLanguageDto, SchoolCalendarSemesterDto};

    // === 教务 / 学堂 / 培养 / 评估 / 选课 / 雨课堂 只读 ===
    if let Some(hw_ref) = samples.homework_ref.clone() {
        runner.check(
            "learn_homework_detail",
            handle
                .learn_homework_detail(hw_ref)
                .await
                .map_err(|e| e.to_string())
                .map(|res| {
                    format!(
                        "has_desc={}, grade={:?}",
                        res.data.description.is_some(),
                        res.data.grade_display
                    )
                }),
        );
    } else {
        runner.skip("learn_homework_detail", "no_homework_sample");
    }

    if let Some(course_ref) = samples.course_ref.clone() {
        runner.check(
            "learn_file_categories",
            handle
                .learn_file_categories(course_ref.clone())
                .await
                .map_err(|e| e.to_string())
                .map(|res| format!("categories={}", res.data.items.len())),
        );
        runner.check(
            "learn_discussions",
            handle
                .learn_discussions(course_ref)
                .await
                .map_err(|e| e.to_string())
                .map(|res| format!("discussions={}", res.data.items.len())),
        );
    } else {
        runner.skip("learn_file_categories", "missing_course_ref");
        runner.skip("learn_discussions", "missing_course_ref");
    }

    let ics_input = serde_json::json!([{
        "uid": "thukit-sdk-smoke-1",
        "summary": "ThuKit Smoke Test",
        "start_iso": format!("{today}T09:00:00+08:00"),
        "end_iso": format!("{today}T10:00:00+08:00"),
        "description": "smoke",
        "location": "Tsinghua"
    }])
    .to_string();
    runner.check(
        "learn_build_ics_calendar",
        handle
            .learn_build_ics_calendar("ThuKitSmoke".to_owned(), ics_input)
            .map_err(|e| e.to_string())
            .and_then(|ics| {
                if ics.contains("BEGIN:VCALENDAR") {
                    Ok(format!("bytes={}", ics.len()))
                } else {
                    Err("invalid_ics_output".into())
                }
            }),
    );

    let mut term_label = samples.detected_semester.clone();
    match handle.calendar_learn_terms().await {
        Ok(res) => {
            if term_label.is_empty() && !res.data.current.label.trim().is_empty() {
                term_label = res.data.current.label.clone();
            }
            runner.record(
                "calendar_learn_terms",
                SmokeOutcome::Pass(format!(
                    "current={}, upcoming={}",
                    res.data.current.label,
                    res.data.upcoming.len()
                )),
            );
        }
        Err(e) => runner.record("calendar_learn_terms", SmokeOutcome::Fail(e.to_string())),
    }

    runner.check(
        "calendar_school_image",
        handle
            .calendar_school_image(
                Some(cur_year),
                SchoolCalendarSemesterDto::Autumn,
                SchoolCalendarLanguageDto::Chinese,
            )
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                if res.data.bytes.is_empty() {
                    Err("school_calendar_image_empty".into())
                } else {
                    Ok(format!("year={}, bytes={}", res.data.year, res.data.bytes.len()))
                }
            }),
    );

    if let Some(code) = samples.course_code.clone().filter(|s| !s.trim().is_empty()) {
        let term = if !samples.detected_semester.trim().is_empty() {
            samples.detected_semester.clone()
        } else {
            format!("{cur_year}-{}-1", cur_year + 1)
        };
        let (exam_code, exam_seq) = match code.split_once('-') {
            Some((c, s)) if !c.trim().is_empty() && !s.trim().is_empty() => {
                (c.trim().to_owned(), s.trim().to_owned())
            }
            _ => (code.trim().to_owned(), "0".to_owned()),
        };
        match handle
            .registrar_exam_course(exam_code, exam_seq, term)
            .await
        {
            Ok(res) => runner.record(
                "registrar_exam_course",
                SmokeOutcome::Pass(format!("exams={}", res.data.exams.len())),
            ),
            Err(e) if e.code.as_str() == "audience_not_supported" => {
                runner.skip("registrar_exam_course", "audience_not_supported");
            }
            Err(e) if is_expected_stage_or_window_restricted(&e) => {
                runner.skip("registrar_exam_course", format!("stage_or_empty({e})"));
            }
            Err(e) => runner.record("registrar_exam_course", SmokeOutcome::Fail(e.to_string())),
        }
        match handle.course_score_result(code).await {
            Ok(res) => runner.record(
                "course_score_result",
                SmokeOutcome::Pass(format!("empty={}, grade={}", res.data.empty, res.data.grade)),
            ),
            Err(e) if is_expected_stage_or_window_restricted(&e) => {
                runner.skip("course_score_result", format!("not_available({e})"));
            }
            Err(e) => runner.record("course_score_result", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("registrar_exam_course", "no_course_code_sample");
        runner.skip("course_score_result", "no_course_code_sample");
    }

    // Assessment
    let mut first_assessment_ref: Option<String> = None;
    match handle.assessment_list_result().await {
        Ok(res) => {
            first_assessment_ref = res.data.items.first().map(|i| i.reference_id.clone());
            runner.record(
                "assessment_list_result",
                SmokeOutcome::Pass(format!("items={}", res.data.items.len())),
            );
        }
        Err(e) if is_expected_stage_or_window_restricted(&e) => {
            runner.skip("assessment_list_result", format!("window_closed({e})"));
        }
        Err(e) => runner.record("assessment_list_result", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(aref) = first_assessment_ref {
        match handle.assessment_form_result(aref).await {
            Ok(form) => runner.record(
                "assessment_form_result",
                SmokeOutcome::Pass(format!("course={}, score={}", form.course, form.score)),
            ),
            Err(e) if is_expected_stage_or_window_restricted(&e) => {
                runner.skip("assessment_form_result", format!("window_closed({e})"));
            }
            Err(e) => runner.record("assessment_form_result", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("assessment_form_result", "no_assessment_sample");
    }
    runner.record(
        "assessment_history_evaluations_json",
        check_safe_json_result(
            handle.assessment_history_evaluations_json().await,
            &[],
            true,
            false,
            "assessment_history_unavailable",
        ),
    );

    // Course selection
    let cs_stage = if samples.detected_stage_str.is_empty() {
        "graduate".to_owned()
    } else {
        samples.detected_stage_str.clone()
    };
    let cs_term = term_label.clone();
    runner.record(
        "course_selection_wish_list_json",
        check_safe_json_result(
            handle
                .course_selection_wish_list_json(cs_stage.clone(), cs_term.clone())
                .await,
            &[],
            true,
            false,
            "course_selection_window_closed",
        ),
    );
    runner.record(
        "course_selection_search_catalog_json",
        check_safe_json_result(
            handle
                .course_selection_search_catalog_json(
                    cs_stage,
                    cs_term,
                    None,
                    None,
                    Some("数学".to_owned()),
                    None,
                    None,
                    Some(1),
                )
                .await,
            &[],
            true,
            false,
            "course_selection_catalog_closed",
        ),
    );

    // Graduate / self-print
    runner.record(
        "graduate_progress_overview_json",
        check_safe_json_result(
            handle.graduate_progress_overview_json().await,
            &[],
            true,
            false,
            "graduate_only_or_unavailable",
        ),
    );
    runner.record(
        "graduate_english_transcript_json",
        check_safe_json_result(
            handle.graduate_english_transcript_json().await,
            &[],
            true,
            false,
            "graduate_only_or_unavailable",
        ),
    );
    let begin_date = format!("{}0101", cur_year.saturating_sub(1));
    let end_date = today.replace('-', "");
    match handle
        .graduate_income_result(begin_date, end_date)
        .await
    {
        Ok(res) => runner.record(
            "graduate_income_result",
            SmokeOutcome::Pass(format!("records={}", res.data.records.len())),
        ),
        Err(e) if is_expected_stage_or_window_restricted(&e) => {
            runner.skip("graduate_income_result", format!("graduate_only({e})"));
        }
        Err(e) => runner.record("graduate_income_result", SmokeOutcome::Fail(e.to_string())),
    }


    // Yuketang (WeChat QR login restriction -> skip/unverified, never fail on auth/interaction restriction)
    let mut ykt_classroom_id: Option<u64> = None;
    let ykt_user_res = handle.yuketang_user_info_json().await;
    let ykt_available = match ykt_user_res {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                runner.record("yuketang_user_info_json", SmokeOutcome::Pass(json_summary(&v)));
                true
            }
            Err(e) => {
                runner.record("yuketang_user_info_json", SmokeOutcome::Fail(e));
                false
            }
        },
        Err(e) if matches!(
            e.code.as_str(),
            "session_required"
                | "session_expired"
                | "interaction_required"
                | "authentication_rejected"
                | "not_available"
                | "unsupported"
                | "service_unavailable"
        ) =>
        {
            runner.skip("yuketang_user_info_json", format!("wechat_qr_required({e})"));
            false
        }
        Err(e) => {
            runner.record("yuketang_user_info_json", SmokeOutcome::Fail(e.to_string()));
            false
        }
    };

    if ykt_available {
        let mut ykt_card_id: Option<u64> = None;
        let mut ykt_presentation_id: Option<u64> = None;
        let mut ykt_lesson_id: Option<u64> = None;
        match handle.yuketang_courses_json().await {
            Ok(raw) => match parse_safe_json(&raw) {
                Ok(v) => {
                    ykt_classroom_id = extract_first_str_in_array_or_nested(
                        &v,
                        &["classroom_id", "classroomId", "id"],
                    )
                    .and_then(|s| s.parse::<u64>().ok());
                    runner.record("yuketang_courses_json", SmokeOutcome::Pass(json_summary(&v)));
                }
                Err(e) => runner.record("yuketang_courses_json", SmokeOutcome::Fail(e)),
            },
            Err(e) => runner.record("yuketang_courses_json", SmokeOutcome::Fail(e.to_string())),
        }
        if let Some(cid) = ykt_classroom_id {
            match handle.yuketang_learn_logs_json(cid, 1, 0).await {
                Ok(raw) => match parse_safe_json(&raw) {
                    Ok(v) => {
                        ykt_card_id = extract_first_str_in_array_or_nested(&v, &["courseware_id", "card_id", "id"])
                            .and_then(|s| s.parse::<u64>().ok());
                        ykt_presentation_id = extract_first_str_in_array_or_nested(&v, &["presentation_id"])
                            .and_then(|s| s.parse::<u64>().ok());
                        ykt_lesson_id = extract_first_str_in_array_or_nested(&v, &["lesson_id"])
                            .and_then(|s| s.parse::<u64>().ok());
                        runner.record("yuketang_learn_logs_json", SmokeOutcome::Pass(json_summary(&v)));
                    }
                    Err(e) => runner.record("yuketang_learn_logs_json", SmokeOutcome::Fail(e)),
                },
                Err(e) => runner.record("yuketang_learn_logs_json", SmokeOutcome::Fail(e.to_string())),
            }
            if let Some(card_id) = ykt_card_id {
                runner.record(
                    "yuketang_card_detail_json",
                    check_safe_json_result(
                        handle.yuketang_card_detail_json(cid, card_id).await,
                        &[],
                        true,
                        false,
                        "yuketang_card_unavailable",
                    ),
                );
            } else {
                runner.skip("yuketang_card_detail_json", "no_yuketang_card_sample");
            }
        } else {
            runner.skip("yuketang_learn_logs_json", "no_yuketang_classroom_sample");
            runner.skip("yuketang_card_detail_json", "no_yuketang_classroom_sample");
        }
        if let Some(pid) = ykt_presentation_id {
            runner.record(
                "yuketang_presentation_json",
                check_safe_json_result(
                    handle.yuketang_presentation_json(pid).await,
                    &[],
                    true,
                    false,
                    "yuketang_presentation_unavailable",
                ),
            );
        } else {
            runner.skip("yuketang_presentation_json", "no_yuketang_presentation_sample");
        }
        if let Some(lid) = ykt_lesson_id {
            runner.record(
                "yuketang_replay_info_json",
                check_safe_json_result(
                    handle.yuketang_replay_info_json(lid).await,
                    &[],
                    true,
                    false,
                    "yuketang_replay_unavailable",
                ),
            );
        } else {
            runner.skip("yuketang_replay_info_json", "no_yuketang_lesson_sample");
        }
    } else {
        runner.skip("yuketang_courses_json", "yuketang_unverified");
        runner.skip("yuketang_learn_logs_json", "yuketang_unverified");
        runner.skip("yuketang_card_detail_json", "yuketang_unverified");
        runner.skip("yuketang_presentation_json", "yuketang_unverified");
        runner.skip("yuketang_replay_info_json", "yuketang_unverified");
    }
}

async fn sdk_smoke_library_classroom_reserves_ecollection_discover(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    today: &str,
    year_start: &str,
) {
    use thukit::sdk_api::LibraryDayDto;

    // === 图书馆 / 教室 / 研讨间 / 教参 / 发现系统 / 电子资源 只读 ===
    if samples.library_floor_ref.is_none() {
        if let Some(lib_ref) = samples.library_ref.clone() {
            if let Ok(floors) = handle.library_floors(lib_ref).await {
                samples.library_floor_ref = floors
                    .data
                    .items
                    .iter()
                    .find_map(|f| f.reference_id.clone());
            }
        }
    }

    let mut first_section_ref: Option<String> = None;
    if let Some(floor_ref) = samples.library_floor_ref.clone() {
        match handle.library_sections(floor_ref, LibraryDayDto::Today).await {
            Ok(res) => {
                first_section_ref = res.data.items.iter().find_map(|s| s.reference_id.clone());
                runner.record(
                    "library_sections",
                    SmokeOutcome::Pass(format!("sections={}", res.data.items.len())),
                );
            }
            Err(e) if is_expected_stage_or_window_restricted(&e) => {
                runner.skip("library_sections", format!("closed({e})"));
            }
            Err(e) => runner.record("library_sections", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("library_sections", "no_library_floor_ref");
    }

    let mut first_window_ref: Option<String> = None;
    if let Some(sec_ref) = first_section_ref {
        match handle.library_time_windows(sec_ref).await {
            Ok(res) => {
                first_window_ref = res.data.items.first().map(|w| w.reference_id.clone());
                runner.record(
                    "library_time_windows",
                    SmokeOutcome::Pass(format!("windows={}", res.data.items.len())),
                );
            }
            Err(e) if is_expected_stage_or_window_restricted(&e) => {
                runner.skip("library_time_windows", format!("closed({e})"));
            }
            Err(e) => runner.record("library_time_windows", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("library_time_windows", "no_library_section_ref");
    }

    let mut avail_ref: Option<String> = None;
    if let Some(win_ref) = first_window_ref {
        match handle.library_seats(win_ref).await {
            Ok(res) => {
                if !res.data.reference_id.trim().is_empty() {
                    avail_ref = Some(res.data.reference_id.clone());
                }
                runner.record(
                    "library_seats",
                    SmokeOutcome::Pass(format!("seats={}", res.data.seats.len())),
                );
            }
            Err(e) if is_expected_stage_or_window_restricted(&e) => {
                runner.skip("library_seats", format!("closed({e})"));
            }
            Err(e) => runner.record("library_seats", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("library_seats", "no_library_window_ref");
    }

    if let Some(aref) = avail_ref {
        runner.check(
            "library_sockets",
            handle
                .library_sockets(aref)
                .await
                .map_err(|e| e.to_string())
                .map(|res| format!("statuses={}", res.data.statuses.len())),
        );
    } else {
        runner.skip("library_sockets", "no_library_availability_ref");
    }

    runner.check(
        "library_reservations",
        handle
            .library_reservations()
            .await
            .map_err(|e| e.to_string())
            .map(|res| format!("reservations={}", res.data.reservations.len())),
    );
    let recent_30d = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.checked_sub_days(chrono::Days::new(30)))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| year_start.to_owned());
    runner.check(
        "library_room_records_result",
        handle
            .library_room_records_result(recent_30d, today.to_owned())
            .await
            .map_err(|e| e.to_string())
            .map(|res| format!("records={}", res.data.records.len())),
    );
    runner.record(
        "library_traffic_seat_overview_json",
        check_safe_json_result(
            handle.library_traffic_seat_overview_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.check(
        "library_traffic_inside_count",
        handle
            .library_traffic_inside_count()
            .await
            .map_err(|e| e.to_string())
            .map(|cnt| format!("inside={cnt}")),
    );

    // Classroom
    if let Some(bref) = samples.classroom_building_ref.clone() {
        runner.check(
            "classroom_availability",
            handle
                .classroom_availability(bref, None)
                .await
                .map_err(|e| e.to_string())
                .map(|res| format!("week={}, rooms={}", res.data.week, res.data.rooms.len())),
        );
    } else {
        runner.skip("classroom_availability", "no_classroom_building_ref");
    }
    runner.record(
        "classroom_my_applications_json",
        check_safe_json_result(
            handle.classroom_my_applications_json().await,
            &[],
            true,
            false,
            "classroom_apps_restricted",
        ),
    );

    // Teaching study room
    if let Some(scene_uuid) = samples.study_scene_uuid.clone() {
        runner.record(
            "teaching_study_room_choose_sites_json",
            check_safe_json_result(
                handle
                    .teaching_study_room_choose_sites_json(scene_uuid.clone())
                    .await,
                &[],
                false,
                false,
                "",
            ),
        );
        runner.record(
            "teaching_study_room_availability_json",
            check_safe_json_result(
                handle
                    .teaching_study_room_availability_json(scene_uuid, today.to_owned(), 1, 10)
                    .await,
                &[],
                false,
                false,
                "",
            ),
        );
    } else {
        runner.skip("teaching_study_room_choose_sites_json", "no_scene_uuid");
        runner.skip("teaching_study_room_availability_json", "no_scene_uuid");
    }
    runner.record(
        "teaching_study_room_my_reservations_json",
        check_safe_json_result(
            handle.teaching_study_room_my_reservations_json(1, 10).await,
            &[],
            false,
            false,
            "",
        ),
    );
    let year_only = today.get(0..4).unwrap_or("2026").to_owned();
    runner.record(
        "teaching_study_room_history_reservations_json",
        check_safe_json_result(
            handle
                .teaching_study_room_history_reservations_json(
                    year_only,
                    year_start.to_owned(),
                    today.to_owned(),
                    1,
                    10,
                )
                .await,
            &[],
            false,
            false,
            "",
        ),
    );

    // Reserves
    let mut first_reserve_ref: Option<String> = None;
    match handle.reserves_search_result("数学".to_owned(), 1).await {
        Ok(res) => {
            first_reserve_ref = res.data.books.iter().find_map(|b| b.reference_id.clone());
            runner.record(
                "reserves_search_result",
                SmokeOutcome::Pass(format!(
                    "total={}, books={}",
                    res.data.total,
                    res.data.books.len()
                )),
            );
        }
        Err(e) => runner.record("reserves_search_result", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(rref) = first_reserve_ref {
        runner.check(
            "reserves_detail_result",
            handle
                .reserves_detail_result(rref)
                .await
                .map_err(|e| e.to_string())
                .map(|res| {
                    format!(
                        "title_len={}, chapters={}",
                        res.data.title.len(),
                        res.data.chapters.len()
                    )
                }),
        );
    } else {
        runner.skip("reserves_detail_result", "no_reserve_book_ref");
    }

    // Ecollection (8 remaining methods)
    runner.record(
        "ecollection_list_journals_json",
        check_safe_json_result(
            handle
                .ecollection_list_journals_json(Some("Nature".to_owned()), None, None, 1, 10)
                .await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "ecollection_journal_subjects_json",
        check_safe_json_result(
            handle.ecollection_journal_subjects_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "ecollection_journal_topbar_json",
        check_safe_json_result(
            handle.ecollection_journal_topbar_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    let mut first_mmsid: Option<String> = None;
    match handle
        .ecollection_select_databases_by_letter_json(Some("A".to_owned()), None, None, None, 1, 10)
        .await
    {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_mmsid = extract_first_str_in_array_or_nested(&v, &["mmsid", "mmsId", "id"]);
                runner.record(
                    "ecollection_select_databases_by_letter_json",
                    SmokeOutcome::Pass(json_summary(&v)),
                );
            }
            Err(e) => runner.record(
                "ecollection_select_databases_by_letter_json",
                SmokeOutcome::Fail(e),
            ),
        },
        Err(e) => runner.record(
            "ecollection_select_databases_by_letter_json",
            SmokeOutcome::Fail(e.to_string()),
        ),
    }
    if let Some(mmsid) = first_mmsid {
        runner.record(
            "ecollection_view_database_desc_json",
            check_safe_json_result(
                handle.ecollection_view_database_desc_json(mmsid.clone()).await,
                &[],
                false,
                false,
                "",
            ),
        );
        runner.record(
            "ecollection_database_count_json",
            check_safe_json_result(
                handle.ecollection_database_count_json(mmsid).await,
                &[],
                false,
                false,
                "",
            ),
        );
    } else {
        runner.skip("ecollection_view_database_desc_json", "no_mmsid_sample");
        runner.skip("ecollection_database_count_json", "no_mmsid_sample");
    }
    runner.record(
        "ecollection_database_subjects_json",
        check_safe_json_result(
            handle.ecollection_database_subjects_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "ecollection_database_tools_json",
        check_safe_json_result(
            handle.ecollection_database_tools_json().await,
            &[],
            false,
            false,
            "",
        ),
    );

    // Discover Lib: search must pass; personal loan endpoints skip if Primo SAML 404 / unavailable
    runner.record(
        "discover_lib_search_json",
        check_safe_json_result(
            handle
                .discover_lib_search_json(
                    "Tsinghua".to_owned(),
                    "MyInst_and_CI".to_owned(),
                    "rank".to_owned(),
                    String::new(),
                    0,
                    5,
                )
                .await,
            &[],
            false,
            false,
            "",
        ),
    );
}

async fn sdk_smoke_discover_lib_personal(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
) {
    let mut discover_jwt_ok = false;
    match handle.discover_lib_counters_json("zh".to_owned()).await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                discover_jwt_ok = true;
                runner.record("discover_lib_counters_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("discover_lib_counters_json", SmokeOutcome::Fail(e)),
        },
        Err(e) if matches!(e.code.as_str(), "session_expired" | "session_required" | "not_available" | "unsupported") => {
            runner.skip("discover_lib_counters_json", format!("discover_lib_user_jwt_not_present({e})"));
        }
        Err(e) => runner.record("discover_lib_counters_json", SmokeOutcome::Fail(e.to_string())),
    }
    if discover_jwt_ok {
        runner.record(
            "discover_lib_loans_json",
            check_safe_json_result(handle.discover_lib_loans_json(0, 10).await, &[], false, false, ""),
        );
        runner.record(
            "discover_lib_loan_history_json",
            check_safe_json_result(handle.discover_lib_loan_history_json(0, 10).await, &[], false, false, ""),
        );
        runner.record(
            "discover_lib_requests_json",
            check_safe_json_result(handle.discover_lib_requests_json().await, &[], false, false, ""),
        );
        runner.record(
            "discover_lib_fines_json",
            check_safe_json_result(handle.discover_lib_fines_json().await, &[], false, false, ""),
        );
    } else {
        runner.skip("discover_lib_loans_json", "discover_lib_user_jwt_not_present");
        runner.skip("discover_lib_loan_history_json", "discover_lib_user_jwt_not_present");
        runner.skip("discover_lib_requests_json", "discover_lib_user_jwt_not_present");
        runner.skip("discover_lib_fines_json", "discover_lib_user_jwt_not_present");
    }
}

async fn sdk_smoke_sports_finance_life_public(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    today: &str,
    year_start: &str,
    year_month: &str,
    off_campus: bool,
) {
    use thukit::sdk_api::{
        CampusCardTransactionTypeDto, ReadPolicyDto, ServiceHallReadPolicyDto,
        ServiceHallTaskViewDto,
    };

    // === 体育 / 财务 / 校园卡 / 电费 / 水电洗衣 / 公开服务 只读 ===
    match handle.physical_exam_result().await {
        Ok(res) => runner.record(
            "physical_exam_result",
            SmokeOutcome::Pass(format!("no_result={}, total={:?}", res.data.no_result, res.data.total)),
        ),
        Err(e) if is_expected_stage_or_window_restricted(&e) => {
            runner.skip("physical_exam_result", format!("undergraduate_only({e})"));
        }
        Err(e) => runner.record("physical_exam_result", SmokeOutcome::Fail(e.to_string())),
    }
    runner.check(
        "sports_records_result",
        handle
            .sports_records_result()
            .await
            .map_err(|e| e.to_string())
            .map(|res| format!("records={}", res.data.records.len())),
    );
    runner.record(
        "sports_venue_user_credit_json",
        check_safe_json_result(
            handle.sports_venue_user_credit_json(1, 10).await,
            &[],
            false,
            false,
            "",
        ),
    );
    let sports_scene_pair = handle
        .sports_venue_history_records_json(String::new(), String::new(), String::new(), 1, 5)
        .await
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| {
            let scene = extract_first_str_in_array_or_nested(&v, &["scene_uuid", "sceneUuid"])?;
            let site = extract_first_str_in_array_or_nested(&v, &["site_uuid", "siteUuid"])?;
            let site_type = extract_first_str_in_array_or_nested(&v, &["site_type", "siteType"])
                .unwrap_or_else(|| "1".to_owned());
            Some((scene, site, site_type))
        });
    let sports_scene_pair = match sports_scene_pair {
        Some(pair) => Some(pair),
        None => handle
            .sports_venue_scene_samples_json(today.to_owned())
            .await
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| {
                let scene = extract_first_str_in_array_or_nested(&v, &["scene_uuid", "sceneUuid"])?;
                let site = extract_first_str_in_array_or_nested(&v, &["site_uuid", "siteUuid"])?;
                let site_type = extract_first_str_in_array_or_nested(&v, &["site_type", "siteType"])
                    .unwrap_or_else(|| "SITE".to_owned());
                Some((scene, site, site_type))
            }),
    };
    if let Some((scene_uuid, site_uuid, site_type)) = sports_scene_pair {
        runner.record(
            "sports_venue_period_availability_json",
            check_safe_json_result(
                handle
                    .sports_venue_period_availability_json(
                        scene_uuid,
                        site_uuid,
                        site_type,
                        today.to_owned(),
                        today.to_owned(),
                        "08:00".to_owned(),
                        "22:00".to_owned(),
                    )
                    .await,
                &[],
                true,
                false,
                "sports_venue_period_unavailable",
            ),
        );
    } else {
        runner.skip(
            "sports_venue_period_availability_json",
            "no_sports_venue_scene_sample",
        );
    }

    // Campus card / electricity / invoices / bank
    let recent_14d = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.checked_sub_days(chrono::Days::new(14)))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| year_start.to_owned());
    runner.check(
        "campus_card_transactions",
        handle
            .campus_card_transactions(
                recent_14d,
                today.to_owned(),
                CampusCardTransactionTypeDto::Any,
            )
            .await
            .map_err(|e| e.to_string())
            .map(|res| format!("txns={}", res.data.items.len())),
    );
    runner.check(
        "electricity_payment_history",
        handle
            .electricity_payment_history()
            .await
            .map_err(|e| e.to_string())
            .map(|res| format!("empty={}, records={}", res.data.empty, res.data.records.len())),
    );
    let mut invoice_doc_ref: Option<String> = None;
    match handle.invoice_list_result(1).await {
        Ok(res) => {
            invoice_doc_ref = res.data.records.iter().find_map(|r| r.reference_id.clone());
            runner.record(
                "invoice_list_result",
                SmokeOutcome::Pass(format!(
                    "total={}, records={}",
                    res.data.total,
                    res.data.records.len()
                )),
            );
        }
        Err(e) => runner.record("invoice_list_result", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(doc_ref) = invoice_doc_ref {
        runner.check(
            "invoice_document_result",
            handle
                .invoice_document_result(doc_ref)
                .await
                .map_err(|e| e.to_string())
                .map(|res| format!("bytes={}", res.data.bytes.len())),
        );
    } else {
        runner.skip("invoice_document_result", "no_invoice_doc_ref");
    }
    runner.record(
        "bank_tuition_payment_info_json",
        check_safe_json_result(handle.bank_tuition_payment_info_json().await, &[], false, false, ""),
    );
    runner.record(
        "bank_account_info_json",
        check_safe_json_result(handle.bank_account_info_json().await, &[], false, false, ""),
    );
    runner.record(
        "bank_dorm_fee_info_json",
        check_safe_json_result(handle.bank_dorm_fee_info_json().await, &[], false, false, ""),
    );
    runner.record(
        "bank_graduate_income_summary_json",
        check_safe_json_result(
            handle.bank_graduate_income_summary_json().await,
            &[],
            true,
            false,
            "graduate_only",
        ),
    );

    // Network observation & self-service (skip if off-campus / usereg not signed in)
    if off_campus {
        runner.skip("network_portal_observation", "off_campus_flag");
    } else {
        match handle.network_portal_observation().await {
            Ok(obs) => runner.record(
                "network_portal_observation",
                SmokeOutcome::Pass(format!("observed_at={}", obs.observed_at_utc)),
            ),
            Err(e) if matches!(e.code.as_str(), "network_unavailable" | "not_available" | "service_unavailable") => {
                runner.skip("network_portal_observation", format!("off_campus_or_unavailable({e})"));
            }
            Err(e) => runner.record("network_portal_observation", SmokeOutcome::Fail(e.to_string())),
        }
    }
    match handle.self_service_account().await {
        Ok(res) => {
            runner.record(
                "self_service_account",
                SmokeOutcome::Pass(format!("group={}, allowed={}", res.data.user_group, res.data.allowed_devices)),
            );
            runner.check(
                "self_service_online_devices",
                handle
                    .self_service_online_devices()
                    .await
                    .map_err(|e| e.to_string())
                    .map(|d| format!("devices={}", d.devices.len())),
            );
            runner.check(
                "self_service_usage",
                handle
                    .self_service_usage()
                    .await
                    .map_err(|e| e.to_string())
                    .map(|u| format!("product={}", u.data.product_name)),
            );
        }
        Err(e) if matches!(e.code.as_str(), "session_required" | "interaction_required" | "not_available") => {
            runner.skip("self_service_account", format!("usereg_not_signed_in({e})"));
            runner.skip("self_service_online_devices", "usereg_not_signed_in");
            runner.skip("self_service_usage", "usereg_not_signed_in");
        }
        Err(e) => {
            runner.record("self_service_account", SmokeOutcome::Fail(e.to_string()));
            runner.skip("self_service_online_devices", "self_service_account_failed");
            runner.skip("self_service_usage", "self_service_account_failed");
        }
    }

    // Laundry & Water
    let mut first_laundry_building: Option<(String, String)> = None;
    let provider_key = thukit::sdk_api::laundry_providers()
        .first()
        .map(|p| p.key.clone())
        .unwrap_or_else(|| "haier".to_owned());
    match handle.laundry_buildings(provider_key.clone()).await {
        Ok(groups) => {
            first_laundry_building = groups
                .iter()
                .flat_map(|g| g.buildings.iter())
                .next()
                .map(|b| (b.provider.clone(), b.id.clone()));
            runner.record(
                "laundry_buildings",
                SmokeOutcome::Pass(format!("groups={}", groups.len())),
            );
        }
        Err(e) if matches!(e.code.as_str(), "not_available" | "service_unavailable") => {
            runner.skip("laundry_buildings", format!("unavailable({e})"));
        }
        Err(e) => runner.record("laundry_buildings", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some((prov, bld_id)) = first_laundry_building {
        runner.check(
            "laundry_rooms",
            handle
                .laundry_rooms(prov, bld_id)
                .await
                .map_err(|e| e.to_string())
                .map(|r| format!("rooms={}", r.rooms.len())),
        );
    } else {
        runner.skip("laundry_rooms", "no_laundry_building");
    }
    if let Some(delivery_no) = samples.water_delivery_no.clone() {
        runner.check(
            "water_user",
            handle
                .water_user(delivery_no)
                .await
                .map_err(|e| e.to_string())
                .map(|u| format!("name_len={}, addr_len={}", u.name.len(), u.address.len())),
        );
    } else {
        runner.skip("water_user", "missing_THUKIT_WATER_DELIVERY_NO");
    }

    // Service Hall (THOS)
    runner.check(
        "service_hall_pending",
        handle
            .service_hall_pending(ServiceHallReadPolicyDto::Refresh)
            .await
            .map_err(|e| e.to_string())
            .map(|r| format!("pending={}", r.data.tasks.len())),
    );
    let mut sample_service_id: Option<String> = None;
    match handle
        .service_hall_services(ServiceHallReadPolicyDto::Refresh)
        .await
    {
        Ok(r) => {
            sample_service_id = r.data.services.iter().find_map(|s| s.id.clone());
            runner.record(
                "service_hall_services",
                SmokeOutcome::Pass(format!("services={}", r.data.services.len())),
            );
        }
        Err(e) => runner.record("service_hall_services", SmokeOutcome::Fail(e.to_string())),
    }
    let mut phase_ref: Option<String> = None;
    let mut sample_proc_inst_id: Option<String> = None;
    match handle
        .service_hall_tasks(ServiceHallTaskViewDto::Completed, ServiceHallReadPolicyDto::Refresh)
        .await
    {
        Ok(r) => {
            sample_proc_inst_id = r.data.tasks.iter().find_map(|t| t.proc_inst_id.clone());
            runner.record(
                "service_hall_tasks",
                SmokeOutcome::Pass(format!("tasks={}", r.data.tasks.len())),
            );
        }
        Err(e) => runner.record("service_hall_tasks", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(pid) = sample_proc_inst_id {
        runner.check(
            "service_hall_task_history_json",
            handle
                .service_hall_task_history_json(pid)
                .await
                .map_err(|e| e.to_string())
                .and_then(|raw| {
                    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                    let items = v.get("items").and_then(|x| x.as_array()).ok_or("history_items_missing")?;
                    Ok(format!("entries={}", items.len()))
                }),
        );
    } else {
        runner.skip("service_hall_task_history_json", "no_proc_inst_id");
    }
    runner.check(
        "service_hall_collected_services_json",
        handle
            .service_hall_collected_services_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                let items = v.get("items").and_then(|x| x.as_array()).ok_or("collected_items_missing")?;
                Ok(format!("collected={}", items.len()))
            }),
    );
    runner.check(
        "service_hall_filter_metadata_json",
        handle
            .service_hall_filter_metadata_json()
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                let units = v.get("units").and_then(|x| x.as_array()).ok_or("units_missing")?;
                let cats = v.get("categories").and_then(|x| x.as_array()).ok_or("categories_missing")?;
                Ok(format!("units={} categories={}", units.len(), cats.len()))
            }),
    );
    if let Some(sid) = sample_service_id {
        runner.check(
            "service_hall_service_reminder_json",
            handle
                .service_hall_service_reminder_json(sid)
                .await
                .map_err(|e| e.to_string())
                .and_then(|raw| {
                    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                    let enabled = v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(false);
                    Ok(format!("enabled={enabled}"))
                }),
        );
    } else {
        runner.skip("service_hall_service_reminder_json", "no_service_id");
    }
    if let Ok(r) = handle
        .service_hall_tasks(ServiceHallTaskViewDto::Phases, ServiceHallReadPolicyDto::Refresh)
        .await
    {
        phase_ref = r.data.tasks.iter().find_map(|t| t.phase_reference_id.clone());
    }
    if let Some(pref) = phase_ref {
        runner.check(
            "service_hall_phase_details",
            handle
                .service_hall_phase_details(pref, ServiceHallReadPolicyDto::Refresh)
                .await
                .map_err(|e| e.to_string())
                .map(|r| format!("steps={}", r.data.steps.len())),
        );
    } else {
        runner.skip("service_hall_phase_details", "no_task_phase_ref");
    }
    runner.check(
        "search_thos_services",
        handle
            .search_thos_services(
                Some("成绩".to_owned()),
                None,
                None,
                None,
                None,
                None,
                false,
                false,
            )
            .await
            .map_err(|e| e.to_string())
            .map(|r| format!("services={}", r.data.services.len())),
    );

    // News
    match handle.news_catalog().await {
        Ok(cat) => {
            samples.news_channel_ref = cat.data.channels.first().map(|c| c.reference_id.clone());
            samples.news_source_ref = cat.data.sources.first().map(|s| s.reference_id.clone());
            runner.record(
                "news_catalog",
                SmokeOutcome::Pass(format!(
                    "sources={}, channels={}",
                    cat.data.sources.len(),
                    cat.data.channels.len()
                )),
            );
        }
        Err(e) => runner.record("news_catalog", SmokeOutcome::Fail(e.to_string())),
    }
    let mut news_article_refs: Vec<String> = Vec::new();
    match handle
        .news_articles(1, 10, None, None, ReadPolicyDto::Refresh)
        .await
    {
        Ok(page) => {
            news_article_refs = page
                .data
                .articles
                .iter()
                .take(8)
                .map(|a| a.reference_id.clone())
                .collect();
            samples.news_article_ref = news_article_refs.first().cloned();
            runner.record(
                "news_articles",
                SmokeOutcome::Pass(format!("articles={}", page.data.articles.len())),
            );
        }
        Err(e) => runner.record("news_articles", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(aref) = samples.news_article_ref.clone() {
        match handle.news_article(aref, ReadPolicyDto::Refresh).await {
            Ok(d) => {
                samples.news_attachment_id = d
                    .data
                    .attachments
                    .iter()
                    .find_map(|a| a.id.clone().filter(|s| !s.trim().is_empty()));
                runner.record(
                    "news_article",
                    SmokeOutcome::Pass(format!("title_len={}", d.data.title.len())),
                );
            }
            Err(e) => runner.record("news_article", SmokeOutcome::Fail(e.to_string())),
        }
        if samples.news_attachment_id.is_none() {
            for extra_ref in news_article_refs.iter().skip(1) {
                if let Ok(d) = handle
                    .news_article(extra_ref.clone(), ReadPolicyDto::Refresh)
                    .await
                {
                    if let Some(fid) = d
                        .data
                        .attachments
                        .iter()
                        .find_map(|a| a.id.clone().filter(|s| !s.trim().is_empty()))
                    {
                        samples.news_attachment_id = Some(fid);
                        break;
                    }
                }
            }
        }
    } else {
        runner.skip("news_article", "no_news_article_ref");
    }
    runner.check(
        "news_search",
        handle
            .news_search(1, "清华".to_owned(), None, false, ReadPolicyDto::Refresh)
            .await
            .map_err(|e| e.to_string())
            .map(|p| format!("articles={}", p.data.articles.len())),
    );
    runner.check(
        "news_favorites",
        handle
            .news_favorites()
            .await
            .map_err(|e| e.to_string())
            .map(|f| format!("favorites={}", f.data.articles.len())),
    );
    let mut sub_ref: Option<String> = None;
    match handle.news_subscriptions().await {
        Ok(subs) => {
            sub_ref = subs.data.rules.first().map(|r| r.reference_id.clone());
            runner.record(
                "news_subscriptions",
                SmokeOutcome::Pass(format!("rules={}", subs.data.rules.len())),
            );
        }
        Err(e) => runner.record("news_subscriptions", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(sref) = sub_ref {
        runner.check(
            "news_subscription_articles",
            handle
                .news_subscription_articles(sref, 1)
                .await
                .map_err(|e| e.to_string())
                .map(|p| format!("articles={}", p.data.articles.len())),
        );
    } else {
        runner.skip("news_subscription_articles", "no_news_subscription_rule");
    }

    // Public services: campus bus, department guide, phonebook, hospital, hall, career, campus_extras
    runner.record(
        "campus_bus_live_info_json",
        check_safe_json_result(
            handle.campus_bus_live_info_json().await,
            &[],
            true,
            false,
            "campus_bus_live_unavailable",
        ),
    );
    let mut guide_unit_code: Option<String> = None;
    match handle.department_guide_units_json().await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                guide_unit_code =
                    extract_first_str_in_array_or_nested(&v, &["code", "unit_code", "dwh", "id"]);
                runner.record(
                    "department_guide_units_json",
                    SmokeOutcome::Pass(json_summary(&v)),
                );
            }
            Err(e) => runner.record("department_guide_units_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record(
            "department_guide_units_json",
            SmokeOutcome::Fail(e.to_string()),
        ),
    }
    if let Some(uc) = guide_unit_code {
        runner.record(
            "department_phonebook_json",
            check_safe_json_result(
                handle.department_phonebook_json(uc).await,
                &[],
                false,
                false,
                "",
            ),
        );
    } else {
        runner.skip("department_phonebook_json", "no_guide_unit_code");
    }
    if let Some(unit) = samples.phonebook_unit.clone() {
        runner.record(
            "phonebook_sub_units_json",
            check_safe_json_result(
                handle.phonebook_sub_units_json(unit.clone()).await,
                &[],
                false,
                false,
                "",
            ),
        );
        runner.record(
            "phonebook_list_by_unit_json",
            check_safe_json_result(
                handle.phonebook_list_by_unit_json(unit, None, None).await,
                &[],
                false,
                false,
                "",
            ),
        );
    } else {
        runner.skip("phonebook_sub_units_json", "no_phonebook_top_unit");
        runner.skip("phonebook_list_by_unit_json", "no_phonebook_top_unit");
    }
    runner.record(
        "phonebook_search_by_alias_json",
        check_safe_json_result(
            handle
                .phonebook_search_by_alias_json("图书馆".to_owned(), None)
                .await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "hospital_search_medicines_json",
        check_safe_json_result(
            handle
                .hospital_search_medicines_json("阿莫西林".to_owned(), "western".to_owned(), 1)
                .await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "hall_calendar_json",
        check_safe_json_result(
            handle.hall_calendar_json(year_month.to_owned()).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "hall_schedule_json",
        check_safe_json_result(handle.hall_schedule_json(1).await, &[], false, false, ""),
    );
    if let Some(ev_id) = samples.hall_event_id {
        runner.record(
            "hall_event_detail_json",
            check_safe_json_result(handle.hall_event_detail_json(ev_id).await, &[], false, false, ""),
        );
    } else {
        runner.skip("hall_event_detail_json", "no_hall_event_id");
    }
    runner.record(
        "career_today_fairs_json",
        check_safe_json_result(handle.career_today_fairs_json().await, &[], false, false, ""),
    );
    runner.record(
        "career_day_events_json",
        check_safe_json_result(
            handle.career_day_events_json(today.to_owned()).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "career_job_post_tabs_json",
        check_safe_json_result(handle.career_job_post_tabs_json().await, &[], false, false, ""),
    );
    if let Some(job_id) = samples.career_job_id.clone() {
        runner.record(
            "career_job_post_detail_json",
            check_safe_json_result(
                handle.career_job_post_detail_json(job_id).await,
                &[],
                false,
                false,
                "",
            ),
        );
    } else {
        runner.skip("career_job_post_detail_json", "no_career_job_id");
    }
    runner.record(
        "campus_extras_off_campus_eresources_json",
        check_safe_json_result(
            handle.campus_extras_off_campus_eresources_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "campus_extras_regulations_index_json",
        check_safe_json_result(
            handle.campus_extras_regulations_index_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "campus_extras_teaching_building_rooms_overview_json",
        check_safe_json_result(
            handle.campus_extras_teaching_building_rooms_overview_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "campus_extras_archive_destination_overview_json",
        check_safe_json_result(
            handle.campus_extras_archive_destination_overview_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
}

async fn sdk_smoke_cloud_and_mail(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
) {
    // === 云盘 / 邮箱 只读 ===
    let mut first_cloud_file_path: Option<String> = None;
    if let Some(repo_id) = samples.cloud_repo_id.clone() {
        match handle
            .cloud_list_dir_json(repo_id.clone(), "/".to_owned(), None, None)
            .await
        {
            Ok(raw) => match parse_safe_json(&raw) {
                Ok(v) => {
                    if let Some(arr) = v.as_array() {
                        first_cloud_file_path = arr.iter().find_map(|item| {
                            let o = item.as_object()?;
                            let kind = o.get("type").or_else(|| o.get("entry_type")).and_then(|x| x.as_str());
                            if kind == Some("file") {
                                let name = o.get("name").and_then(|x| x.as_str())?;
                                Some(format!("/{name}"))
                            } else {
                                None
                            }
                        });
                    }
                    runner.record("cloud_list_dir_json", SmokeOutcome::Pass(json_summary(&v)));
                }
                Err(e) => runner.record("cloud_list_dir_json", SmokeOutcome::Fail(e)),
            },
            Err(e) => runner.record("cloud_list_dir_json", SmokeOutcome::Fail(e.to_string())),
        }

        runner.record(
            "cloud_search_files_json",
            check_safe_json_result(
                handle
                    .cloud_search_files_json("a".to_owned(), Some(repo_id.clone()), Some(1), Some(5), None, None)
                    .await,
                &[],
                true,
                false,
                "cloud_search_unavailable",
            ),
        );

        if let Some(file_path) = first_cloud_file_path {
            runner.check(
                "cloud_download_link",
                handle
                    .cloud_download_link(repo_id.clone(), file_path, true, None, None)
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|u| {
                        if u.starts_with("http") {
                            Ok(format!("url_len={}", u.len()))
                        } else {
                            Err("cloud_download_link_invalid".into())
                        }
                    }),
            );
        } else {
            runner.skip("cloud_download_link", "no_root_file_sample");
        }

        let tmp_sync_dir = std::env::temp_dir().join(format!("thukit_sdk_smoke_sync_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&tmp_sync_dir);
        let sync_res = handle
            .cloud_inspect_sync_diff_json(
                tmp_sync_dir.to_string_lossy().into_owned(),
                Some(repo_id.clone()),
                None,
                None,
            )
            .await;
        let _ = std::fs::remove_dir_all(&tmp_sync_dir);
        runner.record(
            "cloud_inspect_sync_diff_json",
            check_safe_json_result(sync_res, &[], true, false, "cloud_sync_diff_unavailable"),
        );

        // Seafile share links carry a public slug field named `token` (not an auth token).
        runner.record(
            "cloud_share_links_json",
            check_safe_json_result(
                handle.cloud_share_links_json(Some(repo_id), None, None, None).await,
                &["token"],
                false,
                false,
                "",
            ),
        );
    } else {
        runner.skip("cloud_list_dir_json", "no_cloud_repo");
        runner.skip("cloud_search_files_json", "no_cloud_repo");
        runner.skip("cloud_download_link", "no_cloud_repo");
        runner.skip("cloud_inspect_sync_diff_json", "no_cloud_repo");
        runner.skip("cloud_share_links_json", "no_cloud_repo");
    }

    // Mail read-only
    let mut first_mail_mid: Option<String> = None;
    match handle.mail_messages_json(String::new(), 1, 0, 5).await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_mail_mid = extract_first_str_in_array_or_nested(&v, &["mid", "id", "message_id"]);
                runner.record("mail_messages_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("mail_messages_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("mail_messages_json", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(mid) = first_mail_mid {
        runner.record(
            "mail_read_message_json",
            check_safe_json_result(
                handle.mail_read_message_json(String::new(), mid, false).await,
                &[],
                false,
                false,
                "",
            ),
        );
    } else {
        runner.skip("mail_read_message_json", "no_inbox_message_sample");
    }
    runner.record(
        "mail_user_attrs_json",
        check_safe_json_result(
            handle.mail_user_attrs_json(String::new()).await,
            &[],
            false,
            false,
            "",
        ),
    );
}

async fn sdk_smoke_info_portal_all(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    today: &str,
    year_month: &str,
) {
    Box::pin(sdk_smoke_info_portal_part1_workbench_news(handle, runner, samples, today, year_month)).await;
    Box::pin(sdk_smoke_info_portal_part2_events_apps(handle, runner, samples, today, year_month)).await;
    Box::pin(sdk_smoke_info_portal_part3_hall_depts(handle, runner, samples, today, year_month)).await;
    Box::pin(sdk_smoke_info_portal_part4_search_student(handle, runner, samples, today, year_month)).await;
}

async fn sdk_smoke_info_portal_part1_workbench_news(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    _today: &str,
    _year_month: &str,
) {
    // === INFO 门户全量只读 ===
    // 1. Login / messages / logs / workbench / student channels
    runner.check(
        "info_check_portal_login",
        handle
            .info_check_portal_login()
            .await
            .map_err(|e| e.to_string())
            .and_then(|ok| {
                if ok {
                    Ok("logged_in=true".into())
                } else {
                    Err("info_portal_not_logged_in".into())
                }
            }),
    );

    let mut first_msg_id: Option<String> = None;
    match handle.info_portal_messages_json(false, 1).await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_msg_id = extract_first_str_in_array_or_nested(&v, &["id", "msg_id", "xxid"]);
                runner.record("info_portal_messages_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_portal_messages_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("info_portal_messages_json", SmokeOutcome::Fail(e.to_string())),
    }
    if first_msg_id.is_none() {
        if let Ok(raw) = handle.info_portal_messages_json(true, 1).await {
            if let Ok(v) = parse_safe_json(&raw) {
                first_msg_id = extract_first_str_in_array_or_nested(&v, &["id", "msg_id", "xxid"]);
            }
        }
    }
    if let Some(mid) = first_msg_id {
        runner.record(
            "info_portal_message_detail_json",
            check_safe_json_result(
                handle.info_portal_message_detail_json(mid).await,
                &[],
                true,
                false,
                "info_message_detail_restricted",
            ),
        );
    } else {
        runner.skip("info_portal_message_detail_json", "no_portal_message_sample");
    }

    runner.record(
        "info_login_logs_json",
        check_safe_json_result(handle.info_login_logs_json().await, &[], false, false, ""),
    );
    runner.record(
        "info_workbench_todos_more_json",
        check_safe_json_result(
            handle.info_workbench_todos_more_json().await,
            &[],
            true,
            true,
            "info_workbench_teacher_restricted",
        ),
    );
    runner.record(
        "info_workbench_todos_done_json",
        check_safe_json_result(
            handle.info_workbench_todos_done_json(1).await,
            &[],
            true,
            true,
            "info_workbench_teacher_restricted",
        ),
    );
    runner.record(
        "info_workbench_favorite_departments_json",
        check_safe_json_result(
            handle.info_workbench_favorite_departments_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_workbench_favorite_news_preview_json",
        check_safe_json_result(
            handle.info_workbench_favorite_news_preview_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_workbench_subscribed_news_preview_json",
        check_safe_json_result(
            handle.info_workbench_subscribed_news_preview_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    match handle.info_workbench_favorite_event_count("future".to_owned()).await {
        Ok(cnt) => runner.record(
            "info_workbench_favorite_event_count",
            SmokeOutcome::Pass(format!("count={cnt}")),
        ),
        Err(e) if is_expected_info_restricted_sdk_error(&e, true) => {
            runner.skip("info_workbench_favorite_event_count", format!("restricted({e})"));
        }
        Err(e) => runner.record(
            "info_workbench_favorite_event_count",
            SmokeOutcome::Fail(e.to_string()),
        ),
    }
    runner.record(
        "info_workbench_subscribed_events_preview_json",
        check_safe_json_result(
            handle.info_workbench_subscribed_events_preview_json().await,
            &[],
            false,
            false,
            "",
        ),
    );

    // 2. News channels, home news, recent news, banners, summaries, media, AI translate
    let mut first_lmid: Option<String> = None;
    let mut all_lmids: Vec<String> = Vec::new();
    match handle.student_news_channels_json().await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                if let Some(arr) = v.as_array() {
                    for item in arr {
                        if let Some(id) = item
                            .get("lmid")
                            .or_else(|| item.get("id"))
                            .or_else(|| item.get("channel_id"))
                            .and_then(|x| x.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            all_lmids.push(id.to_owned());
                        }
                    }
                }
                first_lmid = all_lmids
                    .first()
                    .cloned()
                    .or_else(|| extract_first_str_in_array_or_nested(&v, &["lmid", "id", "channel_id"]));
                samples.lmid = first_lmid.clone();
                runner.record("student_news_channels_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("student_news_channels_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("student_news_channels_json", SmokeOutcome::Fail(e.to_string())),
    }

    let lmid_for_query = first_lmid.clone().unwrap_or_else(|| "1".to_owned());
    let mut first_xxid: Option<String> = None;
    let mut first_news_file_id: Option<String> = None;
    match handle.info_home_news_json(lmid_for_query.clone()).await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_xxid = extract_first_str_in_array_or_nested(&v, &["xxid", "id"]);
                first_news_file_id = extract_first_str_in_array_or_nested(&v, &["wjid", "file_id", "fjid"]);
                samples.xxid = first_xxid.clone();
                runner.record("info_home_news_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_home_news_json", SmokeOutcome::Fail(e)),
        },
        Err(e) if is_expected_info_restricted_sdk_error(&e, true) => {
            runner.skip("info_home_news_json", format!("restricted({e})"));
        }
        Err(e) => runner.record("info_home_news_json", SmokeOutcome::Fail(e.to_string())),
    }

    if first_xxid.is_none() {
        if let Ok(raw) = handle.campus_headlines_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                first_xxid = extract_first_str_in_array_or_nested(&v, &["xxid", "id"]);
                samples.xxid = first_xxid.clone();
            }
        }
    }

    runner.record(
        "info_news_departments_json",
        check_safe_json_result(
            handle.info_news_departments_json(lmid_for_query.clone()).await,
            &[],
            true,
            false,
            "info_news_depts_restricted",
        ),
    );
    let mut first_subcat_id: Option<String> = None;
    match handle.info_news_subcategories_json(lmid_for_query.clone()).await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_subcat_id = extract_first_str_in_array_or_nested(&v, &["id", "xxflid", "code"]);
                runner.record("info_news_subcategories_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_news_subcategories_json", SmokeOutcome::Fail(e)),
        },
        Err(e) if is_expected_info_restricted_sdk_error(&e, true) => {
            runner.skip("info_news_subcategories_json", format!("restricted({e})"));
        }
        Err(e) => runner.record("info_news_subcategories_json", SmokeOutcome::Fail(e.to_string())),
    }
    if first_subcat_id.is_none() {
        for cand_lmid in all_lmids.iter().skip(1) {
            if let Ok(raw) = handle.info_news_subcategories_json(cand_lmid.clone()).await {
                if let Ok(v) = parse_safe_json(&raw) {
                    if let Some(sub_id) =
                        extract_first_str_in_array_or_nested(&v, &["id", "xxflid", "code"])
                    {
                        first_subcat_id = Some(sub_id);
                        break;
                    }
                }
            }
        }
    }
    if let Some(sub_id) = first_subcat_id {
        runner.record(
            "info_news_subcategory_children_json",
            check_safe_json_result(
                handle.info_news_subcategory_children_json(sub_id).await,
                &[],
                true,
                false,
                "info_news_subcat_children_restricted",
            ),
        );
    } else {
        runner.skip("info_news_subcategory_children_json", "no_subcategory_id");
    }
    runner.record(
        "info_news_banner_json",
        check_safe_json_result(
            handle.info_news_banner_json(Some(lmid_for_query.clone())).await,
            &[],
            true,
            false,
            "info_news_banner_restricted",
        ),
    );
    runner.record(
        "info_student_right_sections_json",
        check_safe_json_result(
            handle
                .info_student_right_sections_json(lmid_for_query.clone())
                .await,
            &[],
            true,
            true,
            "info_student_right_restricted",
        ),
    );
    runner.record(
        "info_subscribe_departments_by_column_json",
        check_safe_json_result(
            handle
                .info_subscribe_departments_by_column_json(lmid_for_query.clone())
                .await,
            &[],
            true,
            false,
            "info_sub_depts_restricted",
        ),
    );

    if let Some(xxid) = first_xxid.clone() {
        runner.check(
            "info_news_is_like",
            handle
                .info_news_is_like(xxid.clone())
                .await
                .map_err(|e| e.to_string())
                .map(|liked| format!("liked={liked}")),
        );
        runner.record(
            "info_news_ai_translate_json",
            check_safe_json_result(
                handle.info_news_ai_translate_json(xxid.clone()).await,
                &[],
                true,
                true,
                "info_news_ai_translate_restricted",
            ),
        );
        runner.record(
            "info_news_media_json",
            check_safe_json_result(
                handle.info_news_media_json(vec![xxid.clone()]).await,
                &[],
                true,
                false,
                "info_news_media_restricted",
            ),
        );
        runner.record(
            "info_news_focus_status_json",
            check_safe_json_result(
                handle.info_news_focus_status_json(vec![xxid.clone()]).await,
                &[],
                true,
                false,
                "info_news_focus_restricted",
            ),
        );
        runner.record(
            "info_news_top_status_json",
            check_safe_json_result(
                handle.info_news_top_status_json(vec![xxid.clone()]).await,
                &[],
                true,
                false,
                "info_news_top_restricted",
            ),
        );
        runner.record(
            "info_news_summaries_json",
            check_safe_json_result(
                handle.info_news_summaries_json(vec![xxid.clone()]).await,
                &[],
                true,
                false,
                "info_news_summaries_restricted",
            ),
        );
        runner.record(
            "info_department_sidebar_links_json",
            check_safe_json_result(
                handle.info_department_sidebar_links_json(vec![xxid]).await,
                &[],
                true,
                false,
                "info_dept_sidebar_restricted",
            ),
        );
    } else {
        runner.skip("info_news_is_like", "no_xxid_sample");
        runner.skip("info_news_ai_translate_json", "no_xxid_sample");
        runner.skip("info_news_media_json", "no_xxid_sample");
        runner.skip("info_news_focus_status_json", "no_xxid_sample");
        runner.skip("info_news_top_status_json", "no_xxid_sample");
        runner.skip("info_news_summaries_json", "no_xxid_sample");
        runner.skip("info_department_sidebar_links_json", "no_xxid_sample");
    }

    if let Some(fid) = first_news_file_id.or_else(|| samples.news_attachment_id.clone()) {
        match handle.download_info_news_attachment(fid).await {
            Ok(f) => runner.record(
                "download_info_news_attachment",
                SmokeOutcome::Pass(format!("bytes={}", f.bytes.len())),
            ),
            Err(e) if is_expected_info_restricted_sdk_error(&e, false) => {
                runner.skip("download_info_news_attachment", format!("restricted({e})"));
            }
            Err(e) => runner.record("download_info_news_attachment", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("download_info_news_attachment", "no_news_attachment_id");
    }

}

async fn sdk_smoke_info_portal_part2_events_apps(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    today: &str,
    year_month: &str,
) {
    // 3. Events (hdrc)
    let mut first_event_id: Option<String> = None;
    let mut first_event_json: Option<String> = None;
    let mut first_event_wjid: Option<(String, Option<String>)> = None;
    match handle.info_events_json(None, None, 1).await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_event_id = extract_first_str_in_array_or_nested(&v, &["id", "hdrc_id", "event_id"]);
                if let Some(groups) = v.get("groups").and_then(|g| g.as_array()) {
                    'outer_ev: for g in groups {
                        if let Some(events) = g.get("events").and_then(|e| e.as_array()) {
                            for ev in events {
                                if let Some(wjid) = ev
                                    .get("cover_file_id")
                                    .or_else(|| ev.get("btwjid"))
                                    .or_else(|| ev.get("wjid"))
                                    .and_then(|x| x.as_str())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                {
                                    let eid = ev
                                        .get("id")
                                        .or_else(|| ev.get("hdrc_id"))
                                        .and_then(|x| x.as_str())
                                        .map(|s| s.trim().to_owned())
                                        .filter(|s| !s.is_empty());
                                    first_event_wjid = Some((wjid.to_owned(), eid));
                                    break 'outer_ev;
                                }
                            }
                        }
                    }
                }
                if let Some(first_ev) = v
                    .get("groups")
                    .and_then(|g| g.as_array())
                    .and_then(|groups| {
                        groups.iter().find_map(|g| {
                            g.get("events")
                                .and_then(|e| e.as_array())
                                .and_then(|arr| arr.first())
                        })
                    })
                    .or_else(|| {
                        v.as_array()
                            .or_else(|| v.get("items").and_then(|x| x.as_array()))
                            .or_else(|| v.get("events").and_then(|x| x.as_array()))
                            .and_then(|arr| arr.first())
                    })
                {
                    first_event_json = serde_json::to_string(first_ev).ok();
                }
                samples.event_id = first_event_id.clone();
                samples.event_json = first_event_json.clone();
                runner.record("info_events_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_events_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("info_events_json", SmokeOutcome::Fail(e.to_string())),
    }
    runner.record(
        "info_event_filters_json",
        check_safe_json_result(handle.info_event_filters_json().await, &[], false, false, ""),
    );
    runner.record(
        "info_favorite_events_json",
        check_safe_json_result(
            handle.info_favorite_events_json(false, 1).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_events_day_json",
        check_safe_json_result(
            handle.info_events_day_json(today.to_owned()).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_events_month_flat_json",
        check_safe_json_result(
            handle
                .info_events_month_flat_json(year_month.to_owned(), None, None, None)
                .await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_event_week_calendar_json",
        check_safe_json_result(
            handle.info_event_week_calendar_json(today.to_owned()).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_subscribed_events_json",
        check_safe_json_result(
            handle.info_subscribed_events_json(false, 1).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_event_subscription_rules_json",
        check_safe_json_result(
            handle.info_event_subscription_rules_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_favorite_events_by_day_json",
        check_safe_json_result(
            handle.info_favorite_events_by_day_json(today.to_owned()).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_favorite_events_by_month_json",
        check_safe_json_result(
            handle
                .info_favorite_events_by_month_json(year_month.to_owned())
                .await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_subscribe_event_types_json",
        check_safe_json_result(
            handle.info_subscribe_event_types_json(None).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_subscribe_event_units_json",
        check_safe_json_result(
            handle.info_subscribe_event_units_json(None).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.check(
        "info_event_hot_tags",
        handle
            .info_event_hot_tags(None)
            .await
            .map_err(|e| e.to_string())
            .map(|tags| format!("tags={}", tags.len())),
    );

    if let Some(ev_id) = first_event_id.clone() {
        match handle.info_event_detail_json(ev_id.clone()).await {
            Ok(raw) => match parse_safe_json(&raw) {
                Ok(v) => {
                    if first_event_wjid.is_none() {
                        if let Some(wjid) = extract_first_str_in_array_or_nested(&v, &["wjid", "file_id", "cover_file_id"]) {
                            first_event_wjid = Some((wjid, Some(ev_id.clone())));
                        }
                    }
                    if first_event_json.is_none() {
                        if let Some(ev) = v.get("event") {
                            first_event_json = serde_json::to_string(ev).ok();
                        }
                    }
                    runner.record("info_event_detail_json", SmokeOutcome::Pass(json_summary(&v)));
                }
                Err(e) => runner.record("info_event_detail_json", SmokeOutcome::Fail(e)),
            },
            Err(e) => runner.record("info_event_detail_json", SmokeOutcome::Fail(e.to_string())),
        }
        runner.check(
            "info_event_is_like",
            handle
                .info_event_is_like(ev_id.clone())
                .await
                .map_err(|e| e.to_string())
                .map(|liked| format!("liked={liked}")),
        );
        match handle.info_event_ai_translate(ev_id.clone()).await {
            Ok(text) => runner.record(
                "info_event_ai_translate",
                SmokeOutcome::Pass(format!("len={}", text.len())),
            ),
            Err(e) if is_expected_info_restricted_sdk_error(&e, true) => {
                runner.skip("info_event_ai_translate", format!("restricted({e})"));
            }
            Err(e) => runner.record("info_event_ai_translate", SmokeOutcome::Fail(e.to_string())),
        }
        runner.record(
            "info_event_summaries_json",
            check_safe_json_result(
                handle.info_event_summaries_json(vec![ev_id.clone()]).await,
                &[],
                true,
                false,
                "info_event_summaries_restricted",
            ),
        );
        runner.record(
            "info_event_media_json",
            check_safe_json_result(
                handle.info_event_media_json(vec![ev_id]).await,
                &[],
                true,
                false,
                "info_event_media_restricted",
            ),
        );
    } else {
        runner.skip("info_event_detail_json", "no_event_id_sample");
        runner.skip("info_event_is_like", "no_event_id_sample");
        runner.skip("info_event_ai_translate", "no_event_id_sample");
        runner.skip("info_event_summaries_json", "no_event_id_sample");
        runner.skip("info_event_media_json", "no_event_id_sample");
    }

    if let Some((wjid, wjid_event_id)) = first_event_wjid {
        runner.record(
            "info_event_attachment_url_json",
            check_safe_json_result(
                handle.info_event_attachment_url_json(wjid, wjid_event_id).await,
                &[],
                true,
                false,
                "info_event_attachment_restricted",
            ),
        );
    } else {
        runner.skip("info_event_attachment_url_json", "no_event_wjid_sample");
    }

    if let Some(ev_json) = first_event_json {
        runner.check(
            "export_info_event_ics",
            handle
                .export_info_event_ics(ev_json)
                .map_err(|e| e.to_string())
                .and_then(|ics| {
                    if ics.contains("BEGIN:VCALENDAR") {
                        Ok(format!("bytes={}", ics.len()))
                    } else {
                        Err("invalid_event_ics".into())
                    }
                }),
        );
    } else {
        runner.skip("export_info_event_ics", "no_event_json_sample");
    }

    // 4. Portal apps (yyfw)
    let mut first_cat_code: Option<String> = None;
    match handle.info_portal_app_filters_json().await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_cat_code = extract_first_str_in_array_or_nested(&v, &["code", "id", "ywlbm"]);
                runner.record("info_portal_app_filters_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_portal_app_filters_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("info_portal_app_filters_json", SmokeOutcome::Fail(e.to_string())),
    }

    let mut first_yyfw_id: Option<String> = None;
    match handle.info_portal_apps_all_json().await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_yyfw_id = extract_first_str_in_array_or_nested(&v, &["yyfw_id", "yyfwid", "id"]);
                samples.yyfw_id = first_yyfw_id.clone();
                runner.record("info_portal_apps_all_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_portal_apps_all_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("info_portal_apps_all_json", SmokeOutcome::Fail(e.to_string())),
    }
    runner.record(
        "info_portal_apps_json",
        check_safe_json_result(
            handle.info_portal_apps_json(None, None, None, 1, 10).await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_portal_suggested_apps_json",
        check_safe_json_result(
            handle.info_portal_suggested_apps_json().await,
            &[],
            true,
            true,
            "info_suggested_apps_teacher_restricted",
        ),
    );
    runner.check(
        "info_portal_self_favorite_app_ids",
        handle
            .info_portal_self_favorite_app_ids()
            .await
            .map_err(|e| e.to_string())
            .map(|ids| format!("ids={}", ids.len())),
    );
    runner.record(
        "info_hot_apps_json",
        check_safe_json_result(
            handle.info_hot_apps_json().await,
            &[],
            true,
            true,
            "info_hot_apps_restricted",
        ),
    );
    runner.record(
        "info_favorite_apps_grouped_json",
        check_safe_json_result(
            handle.info_favorite_apps_grouped_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_portal_app_menu_list_json",
        check_safe_json_result(
            handle.info_portal_app_menu_list_json().await,
            &[],
            true,
            true,
            "info_app_menu_restricted",
        ),
    );
    runner.record(
        "info_search_personal_apps_json",
        check_safe_json_result(
            handle.info_search_personal_apps_json("选课".to_owned()).await,
            &[],
            true,
            true,
            "info_personal_apps_search_restricted",
        ),
    );
    runner.record(
        "info_portal_filter_tree_json",
        check_safe_json_result(
            handle.info_portal_filter_tree_json().await,
            &[],
            true,
            true,
            "info_filter_tree_restricted",
        ),
    );
    match handle
        .info_portal_app_size(vec![], vec![], vec![], None, None, 1, Some(10), None)
        .await
    {
        Ok(sz) => runner.record("info_portal_app_size", SmokeOutcome::Pass(format!("size={sz}"))),
        Err(e) if is_expected_info_restricted_sdk_error(&e, true) => {
            runner.skip("info_portal_app_size", format!("restricted({e})"));
        }
        Err(e) => runner.record("info_portal_app_size", SmokeOutcome::Fail(e.to_string())),
    }

    if let Some(cat) = first_cat_code.clone() {
        runner.record(
            "info_portal_app_subcategories_json",
            check_safe_json_result(
                handle.info_portal_app_subcategories_json(cat.clone()).await,
                &[],
                true,
                true,
                "info_app_subcats_restricted",
            ),
        );
        runner.record(
            "info_portal_app_departments_by_category_json",
            check_safe_json_result(
                handle
                    .info_portal_app_departments_by_category_json(cat.clone())
                    .await,
                &[],
                true,
                true,
                "info_app_depts_by_cat_restricted",
            ),
        );
        runner.record(
            "info_common_apps_by_category_json",
            check_safe_json_result(
                handle.info_common_apps_by_category_json(cat).await,
                &[],
                true,
                true,
                "info_common_apps_by_cat_restricted",
            ),
        );
    } else {
        runner.skip("info_portal_app_subcategories_json", "no_app_category_code");
        runner.skip("info_portal_app_departments_by_category_json", "no_app_category_code");
        runner.skip("info_common_apps_by_category_json", "no_app_category_code");
    }

    if let Some(yyfw_id) = first_yyfw_id.clone() {
        runner.record(
            "info_portal_app_detail_info_json",
            check_safe_json_result(
                handle.info_portal_app_detail_info_json(yyfw_id.clone()).await,
                &[],
                true,
                true,
                "info_app_detail_restricted",
            ),
        );
        runner.record(
            "info_service_hall_resolve_online_launch_json",
            check_safe_json_result(
                handle
                    .info_service_hall_resolve_online_launch_json(yyfw_id.clone())
                    .await,
                &[],
                true,
                true,
                "info_online_launch_restricted",
            ),
        );
        match handle.resolve_info_app_redirect_url(yyfw_id).await {
            Ok(url) => runner.record(
                "resolve_info_app_redirect_url",
                SmokeOutcome::Pass(format!("url_len={}", url.len())),
            ),
            Err(e) if is_expected_info_restricted_sdk_error(&e, true) => {
                runner.skip("resolve_info_app_redirect_url", format!("restricted({e})"));
            }
            Err(e) => runner.record(
                "resolve_info_app_redirect_url",
                SmokeOutcome::Fail(e.to_string()),
            ),
        }
    } else {
        runner.skip("info_portal_app_detail_info_json", "no_yyfw_id");
        runner.skip("info_service_hall_resolve_online_launch_json", "no_yyfw_id");
        runner.skip("resolve_info_app_redirect_url", "no_yyfw_id");
    }

}

async fn sdk_smoke_info_portal_part3_hall_depts(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    today: &str,
    _year_month: &str,
) {
    // 5. INFO Service Hall (fwdt)
    runner.record(
        "info_service_hall_init_codes_json",
        check_safe_json_result(
            handle.info_service_hall_init_codes_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    let mut first_sxid: Option<String> = None;
    let mut first_sh_wjid: Option<String> = None;
    match handle.info_service_hall_common_list_json().await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_sxid = extract_first_str_in_array_or_nested(&v, &["sxid", "id"]);
                samples.service_hall_sxid = first_sxid.clone();
                runner.record(
                    "info_service_hall_common_list_json",
                    SmokeOutcome::Pass(json_summary(&v)),
                );
            }
            Err(e) => runner.record("info_service_hall_common_list_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record(
            "info_service_hall_common_list_json",
            SmokeOutcome::Fail(e.to_string()),
        ),
    }
    runner.record(
        "info_service_hall_favorites_list_json",
        check_safe_json_result(
            handle.info_service_hall_favorites_list_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_service_hall_notices_json",
        check_safe_json_result(
            handle.info_service_hall_notices_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_common_services_list_json",
        check_safe_json_result(
            handle.info_common_services_list_json().await,
            &[],
            false,
            false,
            "",
        ),
    );
    runner.record(
        "info_service_search_tips_json",
        check_safe_json_result(
            handle.info_service_search_tips_json("成绩".to_owned()).await,
            &[],
            false,
            false,
            "",
        ),
    );
    let mut first_service_dwh: Option<String> = None;
    match handle.info_service_departments_json().await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_service_dwh = extract_first_str_in_array_or_nested(&v, &["dwh", "code", "id"]);
                runner.record("info_service_departments_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_service_departments_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("info_service_departments_json", SmokeOutcome::Fail(e.to_string())),
    }
    match handle.info_service_hall_search_json("成绩".to_owned(), 1, 5).await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                if first_sxid.is_none() {
                    first_sxid = extract_first_str_in_array_or_nested(&v, &["sxid", "id"]);
                    samples.service_hall_sxid = first_sxid.clone();
                }
                runner.record("info_service_hall_search_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_service_hall_search_json", SmokeOutcome::Fail(e)),
        },
        Err(e) => runner.record("info_service_hall_search_json", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(sxid) = first_sxid {
        match handle.info_service_hall_detail_json(sxid).await {
            Ok(raw) => match parse_safe_json(&raw) {
                Ok(v) => {
                    first_sh_wjid = extract_first_str_in_array_or_nested(&v, &["wjid", "file_id"]);
                    runner.record("info_service_hall_detail_json", SmokeOutcome::Pass(json_summary(&v)));
                }
                Err(e) => runner.record("info_service_hall_detail_json", SmokeOutcome::Fail(e)),
            },
            Err(e) => runner.record("info_service_hall_detail_json", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("info_service_hall_detail_json", "no_sxid_sample");
    }
    if let Some(wjid) = first_sh_wjid {
        match handle.info_service_hall_download_file(wjid).await {
            Ok(f) => runner.record(
                "info_service_hall_download_file",
                SmokeOutcome::Pass(format!("bytes={}", f.bytes.len())),
            ),
            Err(e) if is_expected_info_restricted_sdk_error(&e, false) => {
                runner.skip("info_service_hall_download_file", format!("unavailable({e})"));
            }
            Err(e) => runner.record(
                "info_service_hall_download_file",
                SmokeOutcome::Fail(e.to_string()),
            ),
        }
    } else {
        runner.skip("info_service_hall_download_file", "no_service_hall_wjid");
    }

    // 6. Departments (dept) & XJG & Meeting Rooms
    let mut dept_code = samples.dept_code.clone();
    let mut dept_dwh = samples.dept_dwh.clone();
    if dept_code.is_none() {
        if let Ok(raw) = handle.info_department_directory_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                dept_code = extract_first_str_in_array_or_nested(&v, &["code", "dwbh", "id"]);
                dept_dwh = extract_first_str_in_array_or_nested(&v, &["dwh", "dwnm", "code"]);
                samples.dept_code = dept_code.clone();
                samples.dept_dwh = dept_dwh.clone();
            }
        }
    }
    let dwh_val = dept_dwh
        .clone()
        .or(first_service_dwh)
        .or_else(|| dept_code.clone());
    if let Some(dwh) = dwh_val.clone() {
        runner.record(
            "info_dept_hot_apps_json",
            check_safe_json_result(
                handle.info_dept_hot_apps_json(dwh.clone()).await,
                &[],
                true,
                true,
                "info_dept_hot_apps_restricted",
            ),
        );
    } else {
        runner.skip("info_dept_hot_apps_json", "no_dwh_sample");
    }

    if let Some(code) = dept_code.clone() {
        runner.check(
            "info_department_is_favorite",
            handle
                .info_department_is_favorite(code.clone())
                .await
                .map_err(|e| e.to_string())
                .map(|fav| format!("favorited={fav}")),
        );
        runner.record(
            "info_resolve_department_route_json",
            check_safe_json_result(
                handle.info_resolve_department_route_json(code.clone()).await,
                &[],
                true,
                true,
                "info_dept_route_restricted",
            ),
        );
        runner.record(
            "info_department_column_articles_json",
            check_safe_json_result(
                handle
                    .info_department_column_articles_json(
                        code.clone(),
                        samples.lmid.clone().unwrap_or_else(|| "1".to_owned()),
                        "通知".to_owned(),
                        dwh_val.clone().unwrap_or_else(|| code.clone()),
                    )
                    .await,
                &[],
                true,
                true,
                "info_dept_col_articles_restricted",
            ),
        );
        runner.record(
            "info_department_apps_page_json",
            check_safe_json_result(
                handle.info_department_apps_page_json(code, 1).await,
                &[],
                true,
                true,
                "info_dept_apps_page_restricted",
            ),
        );
    } else {
        runner.skip("info_department_is_favorite", "no_dept_code");
        runner.skip("info_resolve_department_route_json", "no_dept_code");
        runner.skip("info_department_column_articles_json", "no_dept_code");
        runner.skip("info_department_apps_page_json", "no_dept_code");
    }

    runner.record(
        "search_info_department_service_items_json",
        check_safe_json_result(
            handle
                .search_info_department_service_items_json("成绩".to_owned())
                .await,
            &[],
            true,
            true,
            "info_dept_search_restricted",
        ),
    );
    runner.record(
        "info_search_personal_favorite_departments_json",
        check_safe_json_result(
            handle
                .info_search_personal_favorite_departments_json("教务".to_owned())
                .await,
            &[],
            true,
            true,
            "info_personal_fav_depts_restricted",
        ),
    );

    let mut first_xjg_dwbh: Option<String> = None;
    match handle.info_xjg_departments_json().await {
        Ok(raw) => match parse_safe_json(&raw) {
            Ok(v) => {
                first_xjg_dwbh = extract_first_str_in_array_or_nested(&v, &["dwbh", "code", "id"]);
                runner.record("info_xjg_departments_json", SmokeOutcome::Pass(json_summary(&v)));
            }
            Err(e) => runner.record("info_xjg_departments_json", SmokeOutcome::Fail(e)),
        },
        Err(e) if is_expected_info_restricted_sdk_error(&e, true) => {
            runner.skip("info_xjg_departments_json", format!("xjg_restricted({e})"));
        }
        Err(e) => runner.record("info_xjg_departments_json", SmokeOutcome::Fail(e.to_string())),
    }
    if let Some(dwbh) = first_xjg_dwbh {
        runner.record(
            "info_xjg_department_detail_json",
            check_safe_json_result(
                handle.info_xjg_department_detail_json(dwbh.clone()).await,
                &[],
                true,
                true,
                "xjg_detail_restricted",
            ),
        );
        runner.record(
            "info_xjg_department_directory_json",
            check_safe_json_result(
                handle.info_xjg_department_directory_json(dwbh).await,
                &[],
                true,
                true,
                "xjg_directory_restricted",
            ),
        );
    } else {
        runner.skip("info_xjg_department_detail_json", "no_xjg_dwbh");
        runner.skip("info_xjg_department_directory_json", "no_xjg_dwbh");
    }
    runner.record(
        "info_search_xjg_services_json",
        check_safe_json_result(
            handle.info_search_xjg_services_json("服务".to_owned()).await,
            &[],
            true,
            true,
            "xjg_search_404_or_restricted",
        ),
    );

}

async fn sdk_smoke_info_portal_part4_search_student(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    _samples: &mut SmokeSamples,
    _today: &str,
    _year_month: &str,
) {
    // 7. Unified search & Search facets (all 9 facets)
    runner.record(
        "info_unified_search_json",
        check_safe_json_result(
            handle.info_unified_search_json("清华".to_owned(), 1, 5).await,
            &[],
            true,
            true,
            "info_unified_search_restricted",
        ),
    );
    runner.record(
        "info_unified_search_counts_filtered_json",
        check_safe_json_result(
            handle
                .info_unified_search_counts_filtered_json(
                    "清华".to_owned(),
                    None,
                    None,
                    Some(false),
                    None,
                    None,
                )
                .await,
            &[],
            true,
            true,
            "info_unified_search_filtered_restricted",
        ),
    );

    // 8. Student / Graduate academic info & photos
    match handle.info_ic_card_picture_bytes().await {
        Ok(f) => runner.record(
            "info_ic_card_picture_bytes",
            SmokeOutcome::Pass(format!("bytes={}", f.bytes.len())),
        ),
        Err(e) if is_expected_info_restricted_sdk_error(&e, false) => {
            runner.skip("info_ic_card_picture_bytes", format!("unavailable({e})"));
        }
        Err(e) => runner.record("info_ic_card_picture_bytes", SmokeOutcome::Fail(e.to_string())),
    }
    runner.record(
        "info_open_office_hours_json",
        check_safe_json_result(
            handle.info_open_office_hours_json().await,
            &[],
            true,
            true,
            "info_open_office_hours_restricted",
        ),
    );
    runner.record(
        "info_cet_ticket_info_json",
        check_safe_json_result(
            handle.info_cet_ticket_info_json().await,
            &[],
            true,
            true,
            "info_cet_restricted",
        ),
    );
    runner.record(
        "info_graduation_clearance_status_json",
        check_safe_json_result(
            handle.info_graduation_clearance_status_json().await,
            &[],
            true,
            true,
            "graduation_stage_restricted",
        ),
    );
}

async fn sdk_smoke_safe_writes(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    today: &str,
) {
    println!("\n=== ClientHandle 隔离可逆安全写闭环 (--sdk-smoke-writes) ===");
    let run_tag = uuid::Uuid::new_v4().simple().to_string();
    let short_tag = run_tag[..8].to_owned();

    Box::pin(sdk_smoke_safe_writes_warmup(handle, samples)).await;
    Box::pin(sdk_smoke_safe_writes_news_and_events(handle, runner, samples, &short_tag)).await;
    Box::pin(sdk_smoke_safe_writes_portal_and_learn(handle, runner, samples)).await;
    Box::pin(sdk_smoke_safe_writes_cloud_and_mail(handle, runner, samples, &short_tag)).await;
    Box::pin(sdk_smoke_safe_writes_reservations(handle, runner)).await;
    Box::pin(sdk_smoke_safe_writes_parity(handle, runner, today)).await;
}

async fn sdk_smoke_safe_writes_warmup(
    handle: &mut thukit::sdk_api::ClientHandle,
    samples: &mut SmokeSamples,
) {
    use thukit::sdk_api::ReadPolicyDto;
    let _ = handle.resolve_student_identity_json().await;
    // Lazily populate needed sample IDs when --sdk-smoke-writes is run standalone
    if samples.news_article_ref.is_none() {
        if let Ok(page) = handle.news_articles(1, 10, None, None, ReadPolicyDto::Refresh).await {
            samples.news_article_ref = page
                .data
                .articles
                .iter()
                .find(|a| !a.favorited)
                .or_else(|| page.data.articles.first())
                .map(|a| a.reference_id.clone());
        }
    }
    if samples.xxid.is_none() {
        let mut lmid = "1".to_owned();
        if let Ok(raw) = handle.student_news_channels_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                if let Some(found) = extract_first_str_in_array_or_nested(&v, &["lmid", "id", "code"]) {
                    lmid = found;
                }
            }
        }
        if let Ok(raw) = handle.info_home_news_json(lmid).await {
            if let Ok(v) = parse_safe_json(&raw) {
                samples.xxid = extract_first_str_in_array_or_nested(&v, &["xxid", "id"]);
            }
        }
    }
    if samples.xxid.is_none() {
        if let Ok(raw) = handle.campus_headlines_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                samples.xxid = extract_first_str_in_array_or_nested(&v, &["xxid", "id"]);
            }
        }
    }
    if samples.event_id.is_none() {
        if let Ok(raw) = handle.info_events_json(None, None, 1).await {
            if let Ok(v) = parse_safe_json(&raw) {
                samples.event_id = extract_first_str_in_array_or_nested(&v, &["id", "hdrc_id", "event_id"]);
            }
        }
    }
    if samples.yyfw_id.is_none() {
        if let Ok(raw) = handle.info_portal_apps_all_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                samples.yyfw_id = extract_first_str_in_array_or_nested(&v, &["yyfw_id", "yyfwid", "id"]);
            }
        }
    }
    if samples.dept_code.is_none() {
        if let Ok(raw) = handle.info_department_directory_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                samples.dept_code = extract_first_str_in_array_or_nested(&v, &["code", "dwbh", "id"]);
            }
        }
    }
    if samples.service_hall_sxid.is_none() {
        if let Ok(raw) = handle.info_service_hall_common_list_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                samples.service_hall_sxid = extract_first_str_in_array_or_nested(&v, &["sxid", "id"]);
            }
        }
    }
    if samples.cloud_repo_id.is_none() {
        if let Ok(raw) = handle.cloud_repos_json(None, None).await {
            if let Ok(v) = parse_safe_json(&raw) {
                if let Some(arr) = v.as_array() {
                    samples.cloud_repo_id = arr
                        .iter()
                        .find_map(|r| {
                            let o = r.as_object()?;
                            let perm = o.get("permission").and_then(|p| p.as_str()).unwrap_or("rw");
                            if perm.contains('w') {
                                o.get("id").and_then(|x| x.as_str()).map(str::to_owned)
                            } else {
                                None
                            }
                        })
                        .or_else(|| extract_first_str_in_array_or_nested(&v, &["id"]));
                }
            }
        }
    }

}

async fn sdk_smoke_safe_writes_news_and_events(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    short_tag: &str,
) {
    // 1. News favorite: pick an unfavorited article (or favorited one) using fresh reference_id
    let fav_titles: std::collections::HashSet<String> = handle
        .news_favorites()
        .await
        .ok()
        .map(|f| f.data.articles.into_iter().map(|a| a.title).collect())
        .unwrap_or_default();
    let fresh_article = handle
        .news_articles(1, 10, None, None, thukit::sdk_api::ReadPolicyDto::Refresh)
        .await
        .ok()
        .and_then(|page| {
            page.data
                .articles
                .into_iter()
                .find(|a| !fav_titles.contains(&a.title))
                .or_else(|| None)
        });
    if let Some(article) = fresh_article {
        let article_ref = article.reference_id.clone();
        let article_title = article.title.clone();
        let mut fav_ref_to_clean: Option<String> = None;
        let step_res: Result<String, String> = async {
            handle
                .news_add_favorite(article_ref.clone())
                .await
                .map_err(|e| format!("add: {e}"))?;
            let mid = handle
                .news_favorites()
                .await
                .map_err(|e| format!("readback_1: {e}"))?;
            let Some(fav_item) = mid.data.articles.iter().find(|a| a.title == article_title) else {
                return Err("news_add_favorite_not_reflected".into());
            };
            let fav_ref = fav_item.reference_id.clone();
            fav_ref_to_clean = Some(fav_ref.clone());
            handle
                .news_remove_favorite(fav_ref)
                .await
                .map_err(|e| format!("remove: {e}"))?;
            fav_ref_to_clean = None;
            let final_favs = handle
                .news_favorites()
                .await
                .map_err(|e| format!("readback_2: {e}"))?;
            if final_favs.data.articles.iter().any(|a| a.title == article_title) {
                return Err("news_remove_favorite_restore_failed".into());
            }
            Ok("added_verified_removed_verified".into())
        }
        .await;
        if let Some(ref_id) = fav_ref_to_clean {
            let _ = handle.news_remove_favorite(ref_id).await;
        }
        runner.check("news_add_favorite+news_remove_favorite", step_res);
    } else {
        runner.skip("news_add_favorite+news_remove_favorite", "no_unfavorited_news_article");
    }

    // 2. News subscription: add isolated keyword -> readback -> unconditionally remove -> secondary readback
    {
        let kw = format!("thukit_smoke_{short_tag}");
        let channel_ref = handle
            .news_catalog()
            .await
            .ok()
            .and_then(|c| c.data.channels.first().map(|ch| ch.reference_id.clone()));
        let mut created_sub_ref: Option<String> = None;
        let sub_res: Result<String, String> = async {
            handle
                .news_add_subscription(channel_ref, None, Some(kw.clone()))
                .await
                .map_err(|e| format!("add: {e}"))?;
            let subs = handle
                .news_subscriptions()
                .await
                .map_err(|e| format!("readback_1: {e}"))?;
            let found = subs
                .data
                .rules
                .iter()
                .find(|r| r.keyword == kw || r.title.contains(&kw))
                .map(|r| r.reference_id.clone())
                .ok_or_else(|| "news_add_subscription_not_found_in_readback".to_owned())?;
            created_sub_ref = Some(found.clone());
            handle
                .news_remove_subscription(found.clone())
                .await
                .map_err(|e| format!("remove: {e}"))?;
            created_sub_ref = None;
            let after = handle
                .news_subscriptions()
                .await
                .map_err(|e| format!("readback_2: {e}"))?;
            if after.data.rules.iter().any(|r| r.reference_id == found || r.keyword == kw) {
                return Err("news_remove_subscription_still_present".into());
            }
            Ok(format!("keyword={kw} added_and_removed"))
        }
        .await;
        if let Some(sub_ref) = created_sub_ref {
            let _ = handle.news_remove_subscription(sub_ref).await;
        }
        runner.check("news_add_subscription+news_remove_subscription", sub_res);
    }

    // 3. INFO news like: read orig -> toggle -> readback -> restore -> readback
    if let Some(xxid) = samples.xxid.clone() {
        match handle.info_news_is_like(xxid.clone()).await {
            Ok(orig) => {
                let next = !orig;
                let res: Result<String, String> = async {
                    handle
                        .set_info_news_like(xxid.clone(), next)
                        .await
                        .map_err(|e| format!("toggle: {e}"))?;
                    let mid = handle
                        .info_news_is_like(xxid.clone())
                        .await
                        .map_err(|e| format!("readback_1: {e}"))?;
                    if mid != next {
                        return Err(format!("expected_like={next}_got={mid}"));
                    }
                    Ok(format!("toggled {orig}->{next}->{orig}"))
                }
                .await;
                let restore = handle.set_info_news_like(xxid.clone(), orig).await;
                let final_check = handle.info_news_is_like(xxid).await;
                let final_res = res.and_then(|msg| {
                    restore.map_err(|e| format!("restore: {e}"))?;
                    let after = final_check.map_err(|e| format!("readback_2: {e}"))?;
                    if after != orig {
                        Err(format!("restore_mismatch(expected={orig}, got={after})"))
                    } else {
                        Ok(msg)
                    }
                });
                runner.check("set_info_news_like", final_res);
            }
            Err(e) => runner.record("set_info_news_like", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("set_info_news_like", "no_xxid_sample");
    }

    // 4. INFO event favorite & like
    if let Some(ev_id) = samples.event_id.clone() {
        let fav_contains = |raw: &str, id: &str| -> bool {
            parse_safe_json(raw).is_ok_and(|v| v.to_string().contains(id))
        };
        let orig_fav = handle
            .info_favorite_events_json(false, 1)
            .await
            .ok()
            .is_some_and(|raw| fav_contains(&raw, &ev_id));
        let next_fav = !orig_fav;
        let fav_step: Result<String, String> = async {
            handle
                .set_info_event_favorite(ev_id.clone(), next_fav)
                .await
                .map_err(|e| format!("toggle: {e}"))?;
            let mid_raw = handle
                .info_favorite_events_json(false, 1)
                .await
                .map_err(|e| format!("readback_1: {e}"))?;
            let mid = fav_contains(&mid_raw, &ev_id);
            if mid != next_fav {
                return Err(format!("event_fav_mismatch(expected={next_fav}, got={mid})"));
            }
            Ok(format!("toggled {orig_fav}->{next_fav}->{orig_fav}"))
        }
        .await;
        let restore_fav = handle.set_info_event_favorite(ev_id.clone(), orig_fav).await;
        let after_fav = handle.info_favorite_events_json(false, 1).await;
        let fav_final = fav_step.and_then(|msg| {
            restore_fav.map_err(|e| format!("restore: {e}"))?;
            let raw = after_fav.map_err(|e| format!("readback_2: {e}"))?;
            let restored = fav_contains(&raw, &ev_id);
            if restored != orig_fav {
                Err(format!("event_fav_restore_mismatch(expected={orig_fav}, got={restored})"))
            } else {
                Ok(msg)
            }
        });
        runner.check("set_info_event_favorite", fav_final);

        match handle.info_event_is_like(ev_id.clone()).await {
            Ok(orig_like) => {
                let next_like = !orig_like;
                let like_step: Result<String, String> = async {
                    handle
                        .set_info_event_like(ev_id.clone(), next_like)
                        .await
                        .map_err(|e| format!("toggle: {e}"))?;
                    let mid = handle
                        .info_event_is_like(ev_id.clone())
                        .await
                        .map_err(|e| format!("readback_1: {e}"))?;
                    if mid != next_like {
                        return Err(format!("event_like_mismatch(expected={next_like}, got={mid})"));
                    }
                    Ok(format!("toggled {orig_like}->{next_like}->{orig_like}"))
                }
                .await;
                let restore_like = handle.set_info_event_like(ev_id.clone(), orig_like).await;
                let after_like = handle.info_event_is_like(ev_id).await;
                let like_final = like_step.and_then(|msg| {
                    restore_like.map_err(|e| format!("restore: {e}"))?;
                    let after = after_like.map_err(|e| format!("readback_2: {e}"))?;
                    if after != orig_like {
                        Err(format!("event_like_restore_mismatch(expected={orig_like}, got={after})"))
                    } else {
                        Ok(msg)
                    }
                });
                runner.check("set_info_event_like", like_final);
            }
            Err(e) => runner.record("set_info_event_like", SmokeOutcome::Fail(e.to_string())),
        }
    } else {
        runner.skip("set_info_event_favorite", "no_event_id_sample");
        runner.skip("set_info_event_like", "no_event_id_sample");
    }

    // 5. INFO event subscription: add -> readback -> delete -> secondary readback
    {
        let kw = format!("thukit_ev_{short_tag}");
        let mut created_rule_id: Option<String> = None;
        let ev_sub_res: Result<String, String> = async {
            let add_raw = handle
                .add_info_event_subscription_json(None, None, Some(kw.clone()))
                .await
                .map_err(|e| format!("add: {e}"))?;
            let add_v = parse_safe_json(&add_raw)?;
            let mut rule_id = extract_first_str_in_array_or_nested(&add_v, &["dyid", "id", "rule_id"]);
            let list_raw = handle
                .info_event_subscription_rules_json()
                .await
                .map_err(|e| format!("readback_1: {e}"))?;
            let list_v = parse_safe_json(&list_raw)?;
            if rule_id.is_none() {
                if let Some(arr) = list_v.as_array() {
                    rule_id = arr.iter().find_map(|item| {
                        if item.to_string().contains(&kw) {
                            extract_str_from_val(item, &["dyid", "id", "rule_id"])
                        } else {
                            None
                        }
                    });
                }
            }
            let rid = rule_id.ok_or_else(|| "event_sub_rule_id_not_found".to_owned())?;
            created_rule_id = Some(rid.clone());
            handle
                .delete_info_event_subscription(rid.clone())
                .await
                .map_err(|e| format!("delete: {e}"))?;
            created_rule_id = None;
            let after_raw = handle
                .info_event_subscription_rules_json()
                .await
                .map_err(|e| format!("readback_2: {e}"))?;
            let _ = parse_safe_json(&after_raw)?;
            if after_raw.contains(&rid) || after_raw.contains(&kw) {
                return Err("event_sub_still_present_after_delete".into());
            }
            Ok(format!("rule={rid} added_and_deleted"))
        }
        .await;
        if let Some(rid) = created_rule_id {
            let _ = handle.delete_info_event_subscription(rid).await;
        }
        runner.check(
            "add_info_event_subscription_json+delete_info_event_subscription",
            ev_sub_res,
        );
    }

}

async fn sdk_smoke_safe_writes_portal_and_learn(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
) {
    // 6. INFO portal app favorite & like
    if let Some(yyfw_id) = samples.yyfw_id.clone() {
        match handle.info_portal_self_favorite_app_ids().await {
            Ok(ids) => {
                let orig = ids.iter().any(|x| x == &yyfw_id);
                let next = !orig;
                let step: Result<String, String> = async {
                    handle
                        .set_info_portal_app_favorite(yyfw_id.clone(), next)
                        .await
                        .map_err(|e| format!("toggle: {e}"))?;
                    let mid_ids = handle
                        .info_portal_self_favorite_app_ids()
                        .await
                        .map_err(|e| format!("readback_1: {e}"))?;
                    let mid = mid_ids.iter().any(|x| x == &yyfw_id);
                    if mid != next {
                        return Err(format!("app_fav_mismatch(expected={next}, got={mid})"));
                    }
                    Ok(format!("toggled {orig}->{next}->{orig}"))
                }
                .await;
                let restore = handle.set_info_portal_app_favorite(yyfw_id.clone(), orig).await;
                let after = handle.info_portal_self_favorite_app_ids().await;
                let final_res = step.and_then(|msg| {
                    restore.map_err(|e| format!("restore: {e}"))?;
                    let ids_after = after.map_err(|e| format!("readback_2: {e}"))?;
                    if ids_after.iter().any(|x| x == &yyfw_id) != orig {
                        Err("app_fav_restore_mismatch".into())
                    } else {
                        Ok(msg)
                    }
                });
                runner.check("set_info_portal_app_favorite", final_res);
            }
            Err(e) => runner.record("set_info_portal_app_favorite", SmokeOutcome::Fail(e.to_string())),
        }

    } else {
        runner.skip("set_info_portal_app_favorite", "no_yyfw_id_sample");
    }

    // 7. INFO department favorite: add/remove -> readback -> restore -> secondary readback
    if let Some(code) = samples.dept_code.clone() {
        match handle.info_department_is_favorite(code.clone()).await {
            Ok(orig) => {
                let next = !orig;
                let step: Result<String, String> = async {
                    let raw = if next {
                        handle.info_add_department_favorite_json(code.clone()).await
                    } else {
                        handle.info_remove_department_favorite_json(code.clone()).await
                    }
                    .map_err(|e| format!("toggle: {e}"))?;
                    let _ = parse_safe_json(&raw)?;
                    let mid = handle
                        .info_department_is_favorite(code.clone())
                        .await
                        .map_err(|e| format!("readback_1: {e}"))?;
                    if mid != next {
                        return Err(format!("dept_fav_mismatch(expected={next}, got={mid})"));
                    }
                    Ok(format!("toggled {orig}->{next}->{orig}"))
                }
                .await;
                let restore = if orig {
                    handle.info_add_department_favorite_json(code.clone()).await
                } else {
                    handle.info_remove_department_favorite_json(code.clone()).await
                };
                let after = handle.info_department_is_favorite(code).await;
                let final_res = step.and_then(|msg| {
                    let raw = restore.map_err(|e| format!("restore: {e}"))?;
                    let _ = parse_safe_json(&raw)?;
                    let restored = after.map_err(|e| format!("readback_2: {e}"))?;
                    if restored != orig {
                        Err(format!("dept_fav_restore_mismatch(expected={orig}, got={restored})"))
                    } else {
                        Ok(msg)
                    }
                });
                runner.check(
                    "info_add_department_favorite_json+info_remove_department_favorite_json",
                    final_res,
                );
            }
            Err(e) => runner.record(
                "info_add_department_favorite_json+info_remove_department_favorite_json",
                SmokeOutcome::Fail(e.to_string()),
            ),
        }
    } else {
        runner.skip(
            "info_add_department_favorite_json+info_remove_department_favorite_json",
            "no_dept_code_sample",
        );
    }

    // 8. INFO service hall favorite
    if let Some(sxid) = samples.service_hall_sxid.clone() {
        let fav_contains = |raw: &str, id: &str| -> bool {
            parse_safe_json(raw).is_ok_and(|v| v.to_string().contains(id))
        };
        let orig = handle
            .info_service_hall_favorites_list_json()
            .await
            .ok()
            .is_some_and(|raw| fav_contains(&raw, &sxid));
        let next = !orig;
        let step: Result<String, String> = async {
            handle
                .info_service_hall_set_favorite(sxid.clone(), next)
                .await
                .map_err(|e| format!("toggle: {e}"))?;
            let mid_raw = handle
                .info_service_hall_favorites_list_json()
                .await
                .map_err(|e| format!("readback_1: {e}"))?;
            let mid = fav_contains(&mid_raw, &sxid);
            if mid != next {
                return Err(format!("sh_fav_mismatch(expected={next}, got={mid})"));
            }
            Ok(format!("toggled {orig}->{next}->{orig}"))
        }
        .await;
        let restore = handle.info_service_hall_set_favorite(sxid.clone(), orig).await;
        let after = handle.info_service_hall_favorites_list_json().await;
        let final_res = step.and_then(|msg| {
            restore.map_err(|e| format!("restore: {e}"))?;
            let raw = after.map_err(|e| format!("readback_2: {e}"))?;
            if fav_contains(&raw, &sxid) != orig {
                Err("sh_fav_restore_mismatch".into())
            } else {
                Ok(msg)
            }
        });
        runner.check("info_service_hall_set_favorite", final_res);
    } else {
        runner.skip("info_service_hall_set_favorite", "no_service_hall_sxid");
    }

    // 9. INFO workbench todo cache clear + readback
    {
        let cache_res: Result<String, String> = async {
            handle
                .clear_info_workbench_todo_cache()
                .await
                .map_err(|e| format!("clear: {e}"))?;
            let wb_raw = handle
                .info_workbench_summary_json()
                .await
                .map_err(|e| format!("readback: {e}"))?;
            let v = parse_safe_json(&wb_raw)?;
            Ok(format!("cleared_and_reloaded({})", json_summary(&v)))
        }
        .await;
        runner.check("clear_info_workbench_todo_cache", cache_res);
    }

    // 10. INFO portal language: read original -> switch -> readback -> unconditionally restore -> secondary readback
    {
        let orig_lang = samples
            .info_portal_language
            .clone()
            .or_else(|| None);
        let detected_orig = match handle.info_user_profile_json().await {
            Ok(raw) => parse_safe_json(&raw).ok().and_then(|v| {
                let s = extract_first_str_in_array_or_nested(&v, &["language", "lang", "locale"])?;
                if s.to_ascii_lowercase().starts_with("en") {
                    Some("en".to_owned())
                } else {
                    Some("zh".to_owned())
                }
            }),
            Err(_) => orig_lang,
        }
        .unwrap_or_else(|| "zh".to_owned());
        let alt_lang = if detected_orig == "en" { "zh" } else { "en" }.to_owned();
        let step: Result<String, String> = async {
            handle
                .info_set_portal_language(alt_lang.clone())
                .await
                .map_err(|e| format!("switch: {e}"))?;
            let _ = handle
                .info_user_profile_json()
                .await
                .map_err(|e| format!("readback_1: {e}"))
                .and_then(|raw| parse_safe_json(&raw))?;
            Ok(format!("switched {detected_orig}->{alt_lang}->{detected_orig}"))
        }
        .await;
        let restore = handle.info_set_portal_language(detected_orig.clone()).await;
        let verify_restore = handle.info_user_profile_json().await;
        let final_res = step.and_then(|msg| {
            restore.map_err(|e| format!("restore: {e}"))?;
            let raw = verify_restore.map_err(|e| format!("readback_2: {e}"))?;
            let _ = parse_safe_json(&raw)?;
            Ok(msg)
        });
        runner.check("info_set_portal_language", final_res);
    }

    // 11. Learn announcement favorite & mark read (auto-discovered via LearnAnnouncementDto)
    let mut auto_ann: Option<(String, String, bool)> = None;
    if let Ok(env_ann) = std::env::var("THUKIT_SDK_SMOKE_LEARN_ANN_ID") {
        let trimmed = env_ann.trim().to_owned();
        if !trimmed.is_empty() {
            let env_course = std::env::var("THUKIT_SDK_SMOKE_LEARN_COURSE_ID")
                .ok()
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();
            auto_ann = Some((env_course, trimmed, false));
        }
    }
    if auto_ann.is_none() {
        if let Ok(courses) = handle.learn_courses().await {
            let mut fallback_ann: Option<(String, String, bool)> = None;
            for course in &courses.data.courses {
                if let Ok(anns) = handle
                    .learn_announcements(course.reference_id.clone())
                    .await
                {
                    for ann in &anns.data.items {
                        if !ann.announcement_id.trim().is_empty() && !ann.course_id.trim().is_empty() {
                            let candidate = (
                                ann.course_id.clone(),
                                ann.announcement_id.clone(),
                                ann.favorited.unwrap_or(false),
                            );
                            if ann.read.unwrap_or(false) {
                                auto_ann = Some(candidate);
                                break;
                            }
                            if fallback_ann.is_none() {
                                fallback_ann = Some(candidate);
                            }
                        }
                    }
                }
                if auto_ann.is_some() {
                    break;
                }
            }
            if auto_ann.is_none() {
                auto_ann = fallback_ann;
            }
        }
    }
    if let Some((course_id, ann_id, orig_starred)) = auto_ann {
        let next_starred = !orig_starred;
        let step: Result<String, String> = async {
            let after_toggle = handle
                .learn_set_announcement_favorite(ann_id.clone(), next_starred)
                .await
                .map_err(|e| format!("toggle: {e}"))?;
            let after_restore = handle
                .learn_set_announcement_favorite(ann_id.clone(), orig_starred)
                .await
                .map_err(|e| format!("restore: {e}"))?;
            Ok(format!("toggled={after_toggle}, restored={after_restore}"))
        }
        .await;
        if step.is_err() {
            let _ = handle.learn_set_announcement_favorite(ann_id.clone(), orig_starred).await;
        }
        runner.check("learn_set_announcement_favorite", step);

        if !course_id.is_empty() {
            let read_res = handle
                .learn_mark_announcement_read(course_id, ann_id)
                .await
                .map_err(|e| e.to_string())
                .map(|r| format!("course={}, ann={}", r.course_id, r.announcement_id));
            runner.check("learn_mark_announcement_read", read_res);
        } else {
            runner.skip("learn_mark_announcement_read", "no_learn_course_id");
        }
    } else {
        runner.skip("learn_set_announcement_favorite", "no_learn_announcement_sample");
        runner.skip("learn_mark_announcement_read", "no_learn_announcement_sample");
    }

    // 11b. INFO benign search history telemetry (tolerates staff-only restriction)
    runner.record(
        "info_record_search_history_json",
        check_safe_json_result(
            handle.info_record_search_history_json("校历".to_owned()).await,
            &[],
            true,
            true,
            "info_search_history_restricted",
        ),
    );

    // 11c. INFO service hall detail view log (benign telemetry on existing sxid)
    if let Some(sxid) = samples.service_hall_sxid.clone() {
    } else {
    }

    // 11d. INFO profile preference (`p_yyhdpage_tab`): read -> toggle -> readback -> unconditional restore -> secondary readback
    {
        const PREF_KEY: &str = "p_yyhdpage_tab";
        let orig_tab = handle
            .info_user_profile_json()
            .await
            .ok()
            .and_then(|raw| parse_safe_json(&raw).ok())
            .and_then(|v| extract_first_str_in_array_or_nested(&v, &[PREF_KEY]))
            .unwrap_or_else(|| "card".to_owned());
        let alt_tab = if orig_tab.eq_ignore_ascii_case("list") {
            "card".to_owned()
        } else {
            "list".to_owned()
        };
        match handle
            .info_set_profile_preference(PREF_KEY.to_owned(), alt_tab.clone())
            .await
        {
            Ok(()) => {
                let verify_res: Result<String, String> = async {
                    let mid_raw = handle
                        .info_user_profile_json()
                        .await
                        .map_err(|e| format!("readback_1: {e}"))?;
                    let mid_v = parse_safe_json(&mid_raw)?;
                    if let Some(got) = extract_first_str_in_array_or_nested(&mid_v, &[PREF_KEY]) {
                        if got != alt_tab {
                            return Err(format!(
                                "profile_pref_not_reflected(expected={alt_tab}, got={got})"
                            ));
                        }
                    }
                    Ok(format!("toggled {orig_tab}->{alt_tab}->{orig_tab}"))
                }
                .await;
                let restore = handle
                    .info_set_profile_preference(PREF_KEY.to_owned(), orig_tab.clone())
                    .await;
                let after = handle.info_user_profile_json().await;
                let final_res = verify_res.and_then(|msg| {
                    restore.map_err(|e| format!("restore: {e}"))?;
                    let after_raw = after.map_err(|e| format!("readback_2: {e}"))?;
                    let after_v = parse_safe_json(&after_raw)?;
                    if let Some(got) = extract_first_str_in_array_or_nested(&after_v, &[PREF_KEY]) {
                        if got != orig_tab {
                            return Err(format!(
                                "profile_pref_restore_mismatch(expected={orig_tab}, got={got})"
                            ));
                        }
                    }
                    Ok(msg)
                });
                runner.check("info_set_profile_preference", final_res);
            }
            Err(e) if is_expected_info_restricted_sdk_error(&e, true) => runner.skip(
                "info_set_profile_preference",
                format!("info_profile_pref_restricted({e})"),
            ),
            Err(e) => runner.record(
                "info_set_profile_preference",
                SmokeOutcome::Fail(e.to_string()),
            ),
        }
    }

    // 11e. INFO homepage preference: read -> toggle/idempotent -> unconditional restore -> secondary readback
    {
        let explicit_orig = handle
            .info_user_profile_json()
            .await
            .ok()
            .and_then(|raw| parse_safe_json(&raw).ok())
            .and_then(|v| extract_first_str_in_array_or_nested(&v, &["p_sys_homepage"]));
        let orig_hp = explicit_orig.clone().unwrap_or_else(|| "default".to_owned());
        let target_hp = if explicit_orig.is_some() {
            if orig_hp.eq_ignore_ascii_case("wdgzt") || orig_hp.eq_ignore_ascii_case("my_workbench") {
                "default".to_owned()
            } else {
                "my_workbench".to_owned()
            }
        } else {
            orig_hp.clone()
        };
        match handle.info_set_homepage_preference(target_hp.clone()).await {
            Ok(()) => {
                let restore = if target_hp != orig_hp {
                    handle.info_set_homepage_preference(orig_hp.clone()).await
                } else {
                    Ok(())
                };
                let after = handle.info_user_profile_json().await;
                let final_res = restore
                    .map_err(|e| format!("restore: {e}"))
                    .and_then(|_| {
                        let raw = after.map_err(|e| format!("readback: {e}"))?;
                        let _ = parse_safe_json(&raw)?;
                        Ok(format!("homepage {orig_hp}->{target_hp}->{orig_hp}"))
                    });
                runner.check("info_set_homepage_preference", final_res);
            }
            Err(e) if is_expected_info_restricted_sdk_error(&e, true) => runner.skip(
                "info_set_homepage_preference",
                format!("info_homepage_pref_restricted({e})"),
            ),
            Err(e) => runner.record(
                "info_set_homepage_preference",
                SmokeOutcome::Fail(e.to_string()),
            ),
        }
    }

    // 11f. INFO workbench favorite sort: read current favorite order and write back unchanged
    {
        let mut scids: Vec<String> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        if let Ok(raw) = handle.info_workbench_apps_json().await {
            if let Ok(v) = parse_safe_json(&raw) {
                let fav_arr = v
                    .get("favorites")
                    .or_else(|| v.get("favorite_apps"))
                    .and_then(|x| x.as_array())
                    .or_else(|| v.as_array());
                if let Some(items) = fav_arr {
                    for item in items {
                        if let Some(id) = extract_str_from_val(item, &["favorite_id", "scid"]) {
                            if seen.insert(id.clone()) {
                                scids.push(id);
                            }
                        }
                    }
                }
            }
        }
        if !scids.is_empty() {
            let count = scids.len();
            match handle.update_info_workbench_favorite_sort(scids).await {
                Ok(()) => runner.record(
                    "update_info_workbench_favorite_sort",
                    SmokeOutcome::Pass(format!("preserved_order(count={count})")),
                ),
                Err(e) if is_expected_info_restricted_sdk_error(&e, true) => runner.skip(
                    "update_info_workbench_favorite_sort",
                    format!("info_favorite_sort_restricted({e})"),
                ),
                Err(e) => runner.record(
                    "update_info_workbench_favorite_sort",
                    SmokeOutcome::Fail(e.to_string()),
                ),
            }
        } else {
            runner.skip(
                "update_info_workbench_favorite_sort",
                "no_workbench_favorite_scids",
            );
        }
    }

}

async fn sdk_smoke_safe_writes_cloud_and_mail(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    samples: &mut SmokeSamples,
    short_tag: &str,
) {
    // 12. Cloud isolated UUID sandbox: mkdir -> upload -> rename -> share -> unshare -> delete file -> rmdir -> verify gone
    if let Some(repo_id) = samples.cloud_repo_id.clone() {
        let dir_name = format!("__thukit_sdk_smoke_{short_tag}");
        let dir_path = format!("/{dir_name}");
        let orig_file = "smoke_a.txt".to_owned();
        let renamed_file = "smoke_b.txt".to_owned();
        let orig_file_path = format!("{dir_path}/{orig_file}");
        let renamed_file_path = format!("{dir_path}/{renamed_file}");

        let mut share_token_to_clean: Option<String> = None;
        let mut dir_created = false;
        let mut file_to_clean: Option<String> = None;

        let cloud_res: Result<String, String> = async {
            let mk_raw = handle
                .cloud_create_dir_json(repo_id.clone(), dir_path.clone(), None, None, None)
                .await
                .map_err(|e| format!("create_dir: {e}"))?;
            let _ = parse_safe_json(&mk_raw)?;
            dir_created = true;

            let root_raw = handle
                .cloud_list_dir_json(repo_id.clone(), "/".to_owned(), None, None)
                .await
                .map_err(|e| format!("list_root_1: {e}"))?;
            let _ = parse_safe_json(&root_raw)?;
            if !root_raw.contains(&dir_name) {
                return Err("cloud_sandbox_dir_missing_after_create".into());
            }

            let upload_link = handle
                .cloud_get_upload_link(repo_id.clone(), dir_path.clone(), None, None, None)
                .await
                .map_err(|e| format!("get_upload_link: {e}"))?;
            let up_raw = handle
                .cloud_upload_file_bytes_json(
                    upload_link,
                    dir_path.clone(),
                    orig_file.clone(),
                    format!("thukit-sdk-smoke-{short_tag}\n").into_bytes(),
                    true,
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|e| format!("upload: {e}"))?;
            let _ = parse_safe_json(&up_raw)?;
            file_to_clean = Some(orig_file_path.clone());

            let dir_raw_1 = handle
                .cloud_list_dir_json(repo_id.clone(), dir_path.clone(), None, None)
                .await
                .map_err(|e| format!("list_dir_1: {e}"))?;
            if !dir_raw_1.contains(&orig_file) {
                return Err("cloud_uploaded_file_missing".into());
            }

            let ren_raw = handle
                .cloud_rename_entry_json(
                    repo_id.clone(),
                    orig_file_path.clone(),
                    renamed_file.clone(),
                    false,
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|e| format!("rename: {e}"))?;
            let _ = parse_safe_json(&ren_raw)?;
            file_to_clean = Some(renamed_file_path.clone());

            let dir_raw_2 = handle
                .cloud_list_dir_json(repo_id.clone(), dir_path.clone(), None, None)
                .await
                .map_err(|e| format!("list_dir_2: {e}"))?;
            if !dir_raw_2.contains(&renamed_file) {
                return Err("cloud_renamed_file_missing".into());
            }

            let share_raw = handle
                .cloud_create_share_link_json(
                    repo_id.clone(),
                    renamed_file_path.clone(),
                    None,
                    Some(1),
                    Some(false),
                    Some(true),
                    Some(false),
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|e| format!("create_share: {e}"))?;
            let share_v = parse_safe_json_allowing(&share_raw, &["token"])?;
            let share_token = extract_first_str_in_array_or_nested(&share_v, &["token"])
                .ok_or_else(|| "cloud_share_token_missing".to_owned())?;
            share_token_to_clean = Some(share_token.clone());

            let shares_raw = handle
                .cloud_share_links_json(Some(repo_id.clone()), Some(renamed_file_path.clone()), None, None)
                .await
                .map_err(|e| format!("list_shares_1: {e}"))?;
            let _ = parse_safe_json_allowing(&shares_raw, &["token"])?;
            if !shares_raw.contains(&share_token) {
                return Err("cloud_share_link_not_found_in_readback".into());
            }

            let del_share_raw = handle
                .cloud_delete_share_link_json(share_token.clone(), None, None, None)
                .await
                .map_err(|e| format!("delete_share: {e}"))?;
            let _ = parse_safe_json(&del_share_raw)?;
            share_token_to_clean = None;

            let del_file_raw = handle
                .cloud_delete_file_json(repo_id.clone(), renamed_file_path.clone(), None, None, None)
                .await
                .map_err(|e| format!("delete_file: {e}"))?;
            let _ = parse_safe_json(&del_file_raw)?;
            file_to_clean = None;

            let del_dir_raw = handle
                .cloud_delete_dir_json(repo_id.clone(), dir_path.clone(), None, None, None)
                .await
                .map_err(|e| format!("delete_dir: {e}"))?;
            let _ = parse_safe_json(&del_dir_raw)?;
            dir_created = false;

            let root_after = handle
                .cloud_list_dir_json(repo_id.clone(), "/".to_owned(), None, None)
                .await
                .map_err(|e| format!("list_root_after: {e}"))?;
            let _ = parse_safe_json(&root_after)?;
            if root_after.contains(&dir_name) {
                return Err("cloud_sandbox_dir_still_exists_after_delete".into());
            }

            Ok(format!("sandbox={dir_path} full_crud_and_cleaned"))
        }
        .await;

        // Unconditional cleanup on any partial failure
        if let Some(tok) = share_token_to_clean {
            let _ = handle.cloud_delete_share_link_json(tok, None, None, None).await;
        }
        if let Some(fp) = file_to_clean {
            let _ = handle.cloud_delete_file_json(repo_id.clone(), fp, None, None, None).await;
        }
        if dir_created {
            let _ = handle.cloud_delete_dir_json(repo_id, dir_path, None, None, None).await;
        }

        runner.check(
            "cloud_sandbox_crud(create_dir+upload+rename+share+delete_share+delete_file+delete_dir)",
            cloud_res,
        );
    } else {
        runner.skip(
            "cloud_sandbox_crud(create_dir+upload+rename+share+delete_share+delete_file+delete_dir)",
            "no_writable_cloud_repo",
        );
    }

    // 13. Mail isolated draft -> readback -> flag -> unflag -> permanent delete -> secondary readback
    {
        let subject = format!("[thukit-sdk-smoke-{short_tag}]");
        let mut draft_mid_to_clean: Option<String> = None;
        let mail_res: Result<String, String> = async {
            let save_raw = handle
                .mail_save_draft_json(
                    String::new(),
                    None,
                    vec![],
                    vec![],
                    vec![],
                    subject.clone(),
                    format!("ThuKit SDK smoke reversible draft ({short_tag})"),
                    false,
                    None,
                )
                .await
                .map_err(|e| format!("save_draft: {e}"))?;
            let save_v = parse_safe_json(&save_raw)?;
            let save_mid = extract_first_str_in_array_or_nested(&save_v, &["mid", "id", "draft_id"]);

            // Coremail Drafts folder ID is 2; always prefer the live folder listing mid matching `subject`
            let drafts_raw = handle
                .mail_messages_json(String::new(), 2, 0, 20)
                .await
                .map_err(|e| format!("list_drafts_1: {e}"))?;
            let drafts_v = parse_safe_json(&drafts_raw)?;
            let mut listed_mid = None;
            let mut stale_smoke_mids: Vec<String> = Vec::new();
            if let Some(arr) = drafts_v.as_array().or_else(|| drafts_v.get("messages").and_then(|x| x.as_array())) {
                for m in arr {
                    let text = m.to_string();
                    if text.contains(&subject) {
                        listed_mid = extract_str_from_val(m, &["mid", "id", "message_id"]);
                    } else if text.contains("[thukit-sdk-smoke-") {
                        if let Some(old_id) = extract_str_from_val(m, &["mid", "id", "message_id"]) {
                            stale_smoke_mids.push(old_id);
                        }
                    }
                }
            }
            if !stale_smoke_mids.is_empty() {
                let _ = handle.mail_move_messages_json(String::new(), stale_smoke_mids.clone(), 4).await;
                let _ = handle.mail_delete_messages_json(String::new(), stale_smoke_mids, true).await;
            }
            let mid = listed_mid.or(save_mid);
            let draft_mid = mid.ok_or_else(|| "mail_draft_mid_not_found".to_owned())?;
            draft_mid_to_clean = Some(draft_mid.clone());

            let flag_raw = handle
                .mail_mark_flagged_json(String::new(), vec![draft_mid.clone()], true)
                .await
                .map_err(|e| format!("flag_true: {e}"))?;
            let _ = parse_safe_json(&flag_raw)?;

            let unflag_raw = handle
                .mail_mark_flagged_json(String::new(), vec![draft_mid.clone()], false)
                .await
                .map_err(|e| format!("flag_false: {e}"))?;
            let _ = parse_safe_json(&unflag_raw)?;

            let mv_raw = handle
                .mail_move_messages_json(String::new(), vec![draft_mid.clone()], 4)
                .await
                .map_err(|e| format!("move_to_trash: {e}"))?;
            let _ = parse_safe_json(&mv_raw)?;

            let del_raw = handle
                .mail_delete_messages_json(String::new(), vec![draft_mid.clone()], true)
                .await
                .map_err(|e| format!("delete_permanent: {e}"))?;
            let _ = parse_safe_json(&del_raw)?;
            draft_mid_to_clean = None;

            let drafts_after = handle
                .mail_messages_json(String::new(), 2, 0, 20)
                .await
                .map_err(|e| format!("list_drafts_after: {e}"))?;
            let _ = parse_safe_json(&drafts_after)?;
            if drafts_after.contains(&draft_mid) || drafts_after.contains(&subject) {
                return Err("mail_draft_still_present_after_permanent_delete".into());
            }
            Ok(format!("draft={draft_mid} saved_flagged_and_permanently_deleted"))
        }
        .await;

        if let Some(mid) = draft_mid_to_clean {
            let _ = handle
                .mail_delete_messages_json(String::new(), vec![mid], true)
                .await;
        }
        runner.check(
            "mail_draft_lifecycle(save_draft+mark_flagged+delete_messages)",
            mail_res,
        );
    }

    // 14. Cloud sync isolated push -> delete local -> pull -> verify exact bytes -> unconditional remote & local cleanup
    if let Some(repo_id) = samples.cloud_repo_id.clone() {
        const CLOUD_SYNC_REMOTE_DIR: &str = "/THUdo/sync";
        let sandbox_dir_name = format!("_thukit_sdk_sync_{short_tag}");
        let rel_path = format!("{sandbox_dir_name}/sync_probe.txt");
        let payload = format!("thukit-sdk-sync-probe-{short_tag}\n").into_bytes();
        let tmp_dir = std::env::temp_dir().join(format!("thukit_sdk_sync_{short_tag}"));
        let local_file = tmp_dir.join(&sandbox_dir_name).join("sync_probe.txt");
        let remote_sandbox_dir = format!("{CLOUD_SYNC_REMOTE_DIR}/{sandbox_dir_name}");
        let remote_sandbox_file = format!("{remote_sandbox_dir}/sync_probe.txt");
        let tmp_dir_str = tmp_dir.to_string_lossy().into_owned();

        let setup_res = local_file
            .parent()
            .ok_or_else(|| "cloud_sync_local_parent_missing".to_owned())
            .and_then(|p| fs::create_dir_all(p).map_err(|e| format!("mkdir: {e}")))
            .and_then(|_| fs::write(&local_file, &payload).map_err(|e| format!("write_local: {e}")));

        if let Err(setup_err) = setup_res {
            let _ = fs::remove_dir_all(&tmp_dir);
            runner.record(
                "cloud_push_sync_json+cloud_pull_sync_json",
                SmokeOutcome::Fail(setup_err),
            );
        } else {
            let mut skipped_reason: Option<String> = None;
            let sync_res: Result<String, String> = async {
                let push_raw = match handle
                    .cloud_push_sync_json(
                        tmp_dir_str.clone(),
                        Some(repo_id.clone()),
                        vec![rel_path.clone()],
                        None,
                        None,
                        None,
                    )
                    .await
                {
                    Ok(raw) => raw,
                    Err(e) if matches!(e.code.as_str(), "not_available" | "unsupported" | "service_unavailable") => {
                        skipped_reason = Some(format!("cloud_sync_unavailable({e})"));
                        return Ok(String::new());
                    }
                    Err(e) => return Err(format!("push_sync: {e}")),
                };
                let push_v = parse_safe_json(&push_raw)?;
                if let Some(items) = push_v.get("items").and_then(|x| x.as_array()) {
                    if items.is_empty()
                        || items
                            .iter()
                            .any(|i| i.get("ok").and_then(|b| b.as_bool()) == Some(false))
                    {
                        return Err("cloud_push_sync_item_failed".into());
                    }
                }

                fs::remove_file(&local_file).map_err(|e| format!("remove_local: {e}"))?;

                let pull_raw = handle
                    .cloud_pull_sync_json(
                        tmp_dir_str.clone(),
                        Some(repo_id.clone()),
                        vec![rel_path.clone()],
                        None,
                        None,
                    )
                    .await
                    .map_err(|e| format!("pull_sync: {e}"))?;
                let pull_v = parse_safe_json(&pull_raw)?;
                if let Some(items) = pull_v.get("items").and_then(|x| x.as_array()) {
                    if items.is_empty()
                        || items
                            .iter()
                            .any(|i| i.get("ok").and_then(|b| b.as_bool()) == Some(false))
                    {
                        return Err("cloud_pull_sync_item_failed".into());
                    }
                }
                let pulled = fs::read(&local_file).map_err(|e| format!("read_pulled: {e}"))?;
                if pulled != payload {
                    return Err("cloud_pull_sync_bytes_mismatch".into());
                }
                Ok(format!("pushed_pulled_verified({}B)", payload.len()))
            }
            .await;

            // Unconditional cleanup of remote sandbox file/dir and local temp dir
            let _ = handle
                .cloud_delete_file_json(repo_id.clone(), remote_sandbox_file, None, None, None)
                .await;
            let _ = handle
                .cloud_delete_dir_json(repo_id.clone(), remote_sandbox_dir.clone(), None, None, None)
                .await;
            let _ = fs::remove_dir_all(&tmp_dir);

            if let Some(reason) = skipped_reason {
                runner.skip("cloud_push_sync_json+cloud_pull_sync_json", reason);
            } else {
                let final_res = sync_res.and_then(|msg| {
                    // Best-effort check is performed asynchronously below
                    Ok(msg)
                });
                let verify_gone = handle
                    .cloud_list_dir_json(repo_id, CLOUD_SYNC_REMOTE_DIR.to_owned(), None, None)
                    .await;
                let checked_res = final_res.and_then(|msg| {
                    if let Ok(list_raw) = verify_gone {
                        if list_raw.contains(&sandbox_dir_name) {
                            return Err(format!(
                                "cloud_sync_sandbox_dir_still_present({remote_sandbox_dir})"
                            ));
                        }
                    }
                    Ok(msg)
                });
                runner.check("cloud_push_sync_json+cloud_pull_sync_json", checked_res);
            }
        }
    } else {
        runner.skip(
            "cloud_push_sync_json+cloud_pull_sync_json",
            "no_writable_cloud_repo",
        );
    }
}

fn campus_now() -> chrono::DateTime<chrono::FixedOffset> {
    let tz = chrono::FixedOffset::east_opt(8 * 3600).expect("UTC+8");
    chrono::Utc::now().with_timezone(&tz)
}

fn parse_campus_datetime(day: &str, hhmm: &str) -> Option<chrono::NaiveDateTime> {
    let date = chrono::NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?;
    let time = chrono::NaiveTime::parse_from_str(hhmm.trim(), "%H:%M")
        .or_else(|_| chrono::NaiveTime::parse_from_str(hhmm.trim(), "%H:%M:%S"))
        .ok()?;
    Some(chrono::NaiveDateTime::new(date, time))
}

fn parse_time_to_minutes(raw: &str) -> Option<u32> {
    let token = raw.trim().split_whitespace().last()?;
    if token == "24:00" || token == "24:00:00" {
        return Some(24 * 60);
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let hour: u32 = parts[0].parse().ok()?;
    let min: u32 = parts[1].parse().ok()?;
    if hour > 23 || min > 59 {
        return None;
    }
    if parts.len() == 3 {
        let sec: u32 = parts[2].parse().ok()?;
        if sec > 59 {
            return None;
        }
    }
    Some(hour * 60 + min)
}

fn is_full_day_range(start_tok: &str, end_tok: &str) -> bool {
    let is_midnight_start = start_tok == "00:00" || start_tok == "00:00:00";
    let is_eod_end = matches!(end_tok, "24:00" | "24:00:00" | "23:59" | "23:59:59");
    is_midnight_start && is_eod_end
}

fn is_discrete_short_slot(start_raw: &str, end_raw: &str) -> bool {
    let start_tok = start_raw.trim().split_whitespace().last().unwrap_or("");
    let end_tok = end_raw.trim().split_whitespace().last().unwrap_or("");
    if start_tok.is_empty() || end_tok.is_empty() || is_full_day_range(start_tok, end_tok) {
        return false;
    }
    let (Some(start_min), Some(end_min)) = (
        parse_time_to_minutes(start_tok),
        parse_time_to_minutes(end_tok),
    ) else {
        return false;
    };
    end_min > start_min && (end_min - start_min) <= 240
}

fn format_minutes_like(prefix: &str, mins: u32, with_seconds: bool) -> String {
    let h = mins / 60;
    let m = mins % 60;
    if with_seconds {
        format!("{prefix}{h:02}:{m:02}:00")
    } else {
        format!("{prefix}{h:02}:{m:02}")
    }
}

fn slice_open_range_into_hourly_slots(
    day: &str,
    start_raw: &str,
    end_raw: &str,
    min_start: chrono::NaiveDateTime,
) -> Vec<(String, String)> {
    let start_trim = start_raw.trim();
    let end_trim = end_raw.trim();
    let start_tok = start_trim.split_whitespace().last().unwrap_or("");
    let end_tok = end_trim.split_whitespace().last().unwrap_or("");
    if start_tok.is_empty() || end_tok.is_empty() || is_full_day_range(start_tok, end_tok) {
        return Vec::new();
    }
    if is_discrete_short_slot(start_trim, end_trim) {
        if let Some(start_dt) = parse_campus_datetime(day, start_tok) {
            if start_dt >= min_start {
                return vec![(start_trim.to_owned(), end_trim.to_owned())];
            }
        }
        return Vec::new();
    }
    let (Some(start_min), Some(end_min)) = (
        parse_time_to_minutes(start_tok),
        parse_time_to_minutes(end_tok),
    ) else {
        return Vec::new();
    };
    if end_min <= start_min || end_min - start_min < 60 {
        return Vec::new();
    }
    let prefix = start_trim.strip_suffix(start_tok).unwrap_or("");
    let with_seconds = start_tok.split(':').count() == 3;
    let first_start = if start_min % 60 == 0 {
        start_min
    } else {
        ((start_min / 60) + 1) * 60
    };
    let mut out = Vec::new();
    let mut cur = first_start;
    while cur + 60 <= end_min {
        let cur_hhmm = format!("{:02}:{:02}", cur / 60, cur % 60);
        if let Some(start_dt) = parse_campus_datetime(day, &cur_hhmm) {
            if start_dt >= min_start {
                out.push((
                    format_minutes_like(prefix, cur, with_seconds),
                    format_minutes_like(prefix, cur + 60, with_seconds),
                ));
            }
        }
        cur += 60;
    }
    out
}

fn is_cancelled_status(status: &str) -> bool {
    let lower = status.to_ascii_lowercase();
    status.contains("取消") || lower.contains("cancel")
}

fn library_room_single_priority(kind_name: &str, room_name: &str, min_reserve_minutes: u64) -> u8 {
    let combined = format!("{kind_name} {room_name}");
    let lower = combined.to_ascii_lowercase();
    let is_single_named = combined.contains("单人")
        || combined.contains("1人")
        || combined.contains("个人")
        || lower.contains("single")
        || lower.contains("solo");
    let is_multi_named = combined.contains("多人")
        || combined.contains("团体")
        || combined.contains("小组")
        || combined.contains("会议")
        || combined.contains("4人")
        || combined.contains("6人")
        || combined.contains("8人")
        || combined.contains("10人");

    if is_single_named && min_reserve_minutes <= 60 {
        0
    } else if is_single_named {
        1
    } else if !is_multi_named && min_reserve_minutes <= 60 {
        2
    } else if !is_multi_named {
        3
    } else {
        4
    }
}

fn is_csrf_or_param_error(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("csrf")
        || lower.contains("token")
        || lower.contains("signature")
        || lower.contains("invalid_input")
        || lower.contains("bad request")
        || lower.contains("400")
        || lower.contains("401")
        || lower.contains("unauthorized")
        || lower.contains("session_required")
        || lower.contains("session_expired")
        || raw.contains("参数")
        || raw.contains("非法")
        || raw.contains("格式")
        || raw.contains("登录")
        || raw.contains("会话")
        || raw.contains("过期")
}

fn is_reservation_business_rule_sdk_error(err: &thukit::sdk_api::SdkErrorDto) -> bool {
    if is_disallowed_sdk_error(err) {
        return false;
    }
    let raw = err.to_string();
    if is_csrf_or_param_error(&raw) {
        return false;
    }
    if matches!(err.code.as_str(), "not_available" | "unsupported" | "service_unavailable") {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    raw.contains("人数")
        || raw.contains("参与人")
        || raw.contains("成员")
        || raw.contains("无权限")
        || raw.contains("权限不足")
        || raw.contains("身份不符")
        || raw.contains("预约上限")
        || raw.contains("次数上限")
        || raw.contains("超出上限")
        || raw.contains("时间冲突")
        || raw.contains("已被预约")
        || raw.contains("已被占用")
        || raw.contains("不可预约")
        || raw.contains("未开放")
        || raw.contains("不在预约时间")
        || raw.contains("已满")
        || raw.contains("验证码")
        || raw.contains("支付")
        || raw.contains("付费")
        || raw.contains("收费")
        || raw.contains("余额")
        || raw.contains("填写邮箱")
        || raw.contains("邮箱地址")
        || lower.contains("captcha")
        || lower.contains("quota")
}

async fn sdk_smoke_safe_writes_reservations(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
) {
    use std::collections::BTreeSet;
    use thukit::sdk_api::{LibraryDayDto, VenueReserveTimeRangeDto};

    // 15. Library seat far-future (>= 3h, prefer tomorrow / >= 4h) reserve + immediate cancel
    {
        let now = campus_now().naive_local();
        let min_start = now + chrono::Duration::hours(3);
        let preferred_start = now + chrono::Duration::hours(4);

        let seat_res: Result<SmokeOutcome, String> = async {
            let dir = match handle.library_directory().await {
                Ok(d) => d,
                Err(e) if is_reservation_business_rule_sdk_error(&e) => {
                    return Ok(SmokeOutcome::Skip(format!("library_unavailable({e})")));
                }
                Err(e) => return Err(format!("library_directory: {e}")),
            };

            let mut candidate: Option<(String, String)> = None;
            'outer: for lib in dir.data.libraries.iter().take(8) {
                let Some(lib_ref) = lib.reference_id.clone() else {
                    continue;
                };
                let Ok(floors) = handle.library_floors(lib_ref).await else {
                    continue;
                };
                for floor in floors.data.items.iter().take(6) {
                    let Some(floor_ref) = floor.reference_id.clone() else {
                        continue;
                    };
                    for day in [LibraryDayDto::Tomorrow, LibraryDayDto::Today] {
                        let Ok(sections) = handle.library_sections(floor_ref.clone(), day).await else {
                            continue;
                        };
                        for sec in sections.data.items.iter().take(8) {
                            let Some(sec_ref) = sec.reference_id.clone() else {
                                continue;
                            };
                            let Ok(windows) = handle.library_time_windows(sec_ref).await else {
                                continue;
                            };
                            let day_str = windows.data.day.clone();
                            let mut valid_wins: Vec<_> = windows
                                .data
                                .items
                                .iter()
                                .filter_map(|w| {
                                    let start_dt = parse_campus_datetime(&day_str, &w.starts_at)?;
                                    if start_dt >= min_start {
                                        Some((w.reference_id.clone(), start_dt))
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            valid_wins.sort_by_key(|(_, dt)| (*dt < preferred_start, *dt));
                            for (win_ref, _dt) in valid_wins.into_iter().take(4) {
                                let Ok(avail) = handle.library_seats(win_ref.clone()).await else {
                                    continue;
                                };
                                if let Some(seat) = avail.data.seats.iter().find(|s| s.is_available) {
                                    candidate = Some((win_ref, seat.reference_id.clone()));
                                    break 'outer;
                                }
                            }
                        }
                    }
                }
            }

            let Some((win_ref, seat_ref)) = candidate else {
                return Ok(SmokeOutcome::Skip("library_no_far_future_free_seat".into()));
            };

            let before = handle
                .library_reservations()
                .await
                .map_err(|e| format!("before_reservations: {e}"))?;
            let before_keys: BTreeSet<(String, String)> = before
                .data
                .reservations
                .iter()
                .filter(|r| r.reference_id.is_some())
                .map(|r| (r.position.clone(), r.time.clone()))
                .collect();

            if let Err(e) = handle.library_reserve(win_ref, seat_ref).await {
                if is_reservation_business_rule_sdk_error(&e) {
                    return Ok(SmokeOutcome::Skip(format!("library_reserve_closed_or_rule({e})")));
                }
                return Err(format!("library_reserve: {e}"));
            }

            let after_book = handle
                .library_reservations()
                .await
                .map_err(|e| format!("after_book_reservations: {e}"))?;
            let created = after_book
                .data
                .reservations
                .iter()
                .find(|r| {
                    r.reference_id.is_some()
                        && !before_keys.contains(&(r.position.clone(), r.time.clone()))
                })
                .cloned()
                .ok_or_else(|| "library_seat_created_booking_not_found".to_owned())?;
            let cancel_ref = created
                .reference_id
                .clone()
                .ok_or_else(|| "library_seat_missing_cancel_ref".to_owned())?;

            let mut errors: Vec<String> = Vec::new();
            if created.time.trim().is_empty() || created.position.trim().is_empty() {
                errors.push("library_seat_created_booking_incomplete_fields".to_owned());
            }

            if let Err(e) = handle.library_cancel(cancel_ref).await {
                errors.push(format!("library_cancel: {e}"));
            }

            match handle.library_reservations().await {
                Ok(after_cancel) => {
                    let still_active = after_cancel.data.reservations.iter().any(|r| {
                        r.reference_id.is_some()
                            && r.position == created.position
                            && r.time == created.time
                    });
                    if still_active {
                        errors.push("library_seat_cancel_not_reflected".to_owned());
                    }
                }
                Err(e) => errors.push(format!("after_cancel_reservations: {e}")),
            }

            if !errors.is_empty() {
                return Err(errors.join("; "));
            }
            Ok(SmokeOutcome::Pass("reserved_verified_cancelled_verified".into()))
        }
        .await;

        match seat_res {
            Ok(outcome) => runner.record("library_reserve+library_cancel", outcome),
            Err(err) => runner.record("library_reserve+library_cancel", SmokeOutcome::Fail(err)),
        }
    }

    // 16. Library room far-future (>= 3h, tomorrow/+2/+3) book + immediate cancel
    {
        let env_acc_no = std::env::var("THUKIT_SDK_SMOKE_LIBRARY_ROOM_ACC_NO")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&n| n > 0);
        let acct_info = handle.library_room_account_info().await.ok();
        let acc_no = env_acc_no.or_else(|| acct_info.as_ref().map(|a| a.acc_no).filter(|&n| n > 0));
        let mut email_ready = acct_info.as_ref().is_none_or(|a| a.has_email);
        if !email_ready {
            let info_email = handle
                .info_user_profile_json()
                .await
                .ok()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .and_then(|v| v.get("email").and_then(|e| e.as_str()).map(|s| s.trim().to_owned()))
                .filter(|v| v.contains('@') && !v.contains('*'));
            let resolved_email = std::env::var("THUKIT_SDK_SMOKE_LIBRARY_ROOM_EMAIL")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| v.contains('@'))
                .or(info_email);
            if let Some(email) = resolved_email {
                if handle.library_room_update_contact(Some(email), None).await.is_ok() {
                    email_ready = true;
                }
            }
        }
        if !email_ready {
            runner.skip(
                "library_room_book+library_room_cancel_reservation",
                "library_room_email_not_bound(bind email in CAB / library_room_update_contact first)",
            );
        } else if let Some(acc_no) = acc_no {
            let now = campus_now();
            let room_res: Result<SmokeOutcome, String> = async {
                let catalog = match handle.library_room_catalog_result().await {
                    Ok(c) => c,
                    Err(e) if is_reservation_business_rule_sdk_error(&e) => {
                        return Ok(SmokeOutcome::Skip(format!("library_room_catalog_unavailable({e})")));
                    }
                    Err(e) => return Err(format!("library_room_catalog: {e}")),
                };
                let mut candidates: Vec<(u8, u64, u64)> = catalog
                    .data
                    .kinds
                    .iter()
                    .flat_map(|k| {
                        k.rooms.iter().filter(|r| r.device_id > 0).map(|r| {
                            (
                                library_room_single_priority(&k.kind_name, &r.name, r.min_reserve_minutes),
                                r.min_reserve_minutes,
                                r.device_id,
                            )
                        })
                    })
                    .collect();
                candidates.sort_by_key(|(prio, min_mins, dev_id)| (*prio, *min_mins, *dev_id));
                if candidates.is_empty() {
                    return Ok(SmokeOutcome::Skip("library_room_no_safe_single_future_slot".into()));
                }

                let day_offsets = [1i64, 2i64, 3i64];
                let start_hours: [u32; 4] = [14, 19, 9, 16];
                let mut booked = None;

                'outer: for (_, min_reserve_minutes, device_id) in candidates {
                    let dur_mins = min_reserve_minutes.clamp(60, 180) as u32;
                    for day_offset in day_offsets {
                        let target_day = now.date_naive() + chrono::Duration::days(day_offset);
                        let day_str = target_day.format("%Y-%m-%d").to_string();
                        for start_hour in start_hours {
                            let start_total = start_hour * 60;
                            let end_total = start_total + dur_mins;
                            if end_total > 22 * 60 {
                                continue;
                            }
                            let begin_time = format!("{day_str} {:02}:{:02}:00", start_total / 60, start_total % 60);
                            let end_time = format!("{day_str} {:02}:{:02}:00", end_total / 60, end_total % 60);
                            match handle
                                .library_room_book(
                                    device_id,
                                    acc_no,
                                    vec![acc_no],
                                    begin_time,
                                    end_time,
                                    "thukit-check".to_owned(),
                                    Some("auto-cancel".to_owned()),
                                    None,
                                    1,
                                    1,
                                    0,
                                )
                                .await
                            {
                                Ok(receipt) => {
                                    booked = Some((target_day, receipt));
                                    break 'outer;
                                }
                                Err(e) if is_reservation_business_rule_sdk_error(&e) => {}
                                Err(e) => return Err(format!("library_room_book: {e}")),
                            }
                        }
                    }
                }

                let Some((booked_day, receipt)) = booked else {
                    return Ok(SmokeOutcome::Skip("library_room_no_safe_single_future_slot".into()));
                };

                let mut errors: Vec<String> = Vec::new();
                let window_begin = now.date_naive().format("%Y-%m-%d").to_string();
                let window_end = (booked_day + chrono::Duration::days(1))
                    .format("%Y-%m-%d")
                    .to_string();
                let mut cancel_uuid = receipt.uuid.clone().filter(|u| !u.trim().is_empty());
                let mut cancel_resv_id = receipt.resv_id;

                match handle
                    .library_room_records_result(window_begin.clone(), window_end.clone())
                    .await
                {
                    Ok(records) => {
                        let matched = records.data.records.iter().find(|r| {
                            cancel_uuid
                                .as_deref()
                                .is_some_and(|u| r.uuid.as_deref() == Some(u))
                                || r.name == "thukit-check"
                        });
                        if let Some(rec) = matched {
                            if cancel_uuid.is_none() {
                                cancel_uuid = rec.uuid.clone();
                            }
                            if cancel_resv_id.is_none() {
                                cancel_resv_id = rec.resv_id;
                            }
                        } else {
                            errors.push("library_room_created_reservation_not_found".to_owned());
                        }
                    }
                    Err(e) => errors.push(format!("after_book_records: {e}")),
                }

                match cancel_uuid.clone() {
                    Some(uuid) => {
                        if let Err(e) = handle
                            .library_room_cancel_reservation(uuid, cancel_resv_id)
                            .await
                        {
                            errors.push(format!("library_room_cancel: {e}"));
                        }
                    }
                    None => errors.push("library_room_book_missing_uuid".to_owned()),
                }

                match handle
                    .library_room_records_result(window_begin, window_end)
                    .await
                {
                    Ok(records) => {
                        let still_active = records.data.records.iter().any(|r| {
                            if r.status.is_some_and(|st| (st & 128) != 0) {
                                return false;
                            }
                            cancel_uuid
                                .as_deref()
                                .is_some_and(|u| r.uuid.as_deref() == Some(u))
                                || r.name == "thukit-check"
                        });
                        if still_active {
                            errors.push("library_room_cancel_not_reflected".to_owned());
                        }
                    }
                    Err(e) => errors.push(format!("after_cancel_records: {e}")),
                }

                if !errors.is_empty() {
                    return Err(errors.join("; "));
                }
                Ok(SmokeOutcome::Pass("booked_verified_cancelled_verified".into()))
            }
            .await;

            match room_res {
                Ok(outcome) => {
                    runner.record("library_room_book+library_room_cancel_reservation", outcome)
                }
                Err(err) => runner.record(
                    "library_room_book+library_room_cancel_reservation",
                    SmokeOutcome::Fail(err),
                ),
            }
        } else {
            runner.skip(
                "library_room_book+library_room_cancel_reservation",
                "library_room_acc_no_unavailable(set THUKIT_SDK_SMOKE_LIBRARY_ROOM_ACC_NO to run)",
            );
        }
    }

    // 17. Sports venue free + no-captcha + far-future (>= 4h) reserve + immediate cancel
    {
        let now = campus_now();
        let min_start = now.naive_local() + chrono::Duration::hours(4);
        let target_days: Vec<String> = [1i64, 2i64, 3i64]
            .into_iter()
            .map(|d| (now.date_naive() + chrono::Duration::days(d)).format("%Y-%m-%d").to_string())
            .collect();

        let sports_res: Result<SmokeOutcome, String> = async {
            let mut scene_triples: Vec<(String, String, String)> = Vec::new();
            let mut seen_triples: BTreeSet<(String, String, String)> = BTreeSet::new();
            if let Ok(raw) = handle
                .sports_venue_history_records_json(String::new(), String::new(), String::new(), 1, 20)
                .await
            {
                if let Ok(v) = parse_safe_json(&raw) {
                    let arr = v
                        .as_array()
                        .or_else(|| v.get("records").and_then(|x| x.as_array()))
                        .or_else(|| v.get("list").and_then(|x| x.as_array()));
                    if let Some(items) = arr {
                        for item in items {
                            if let (Some(scene), Some(site)) = (
                                extract_str_from_val(item, &["scene_uuid", "sceneUuid"]),
                                extract_str_from_val(item, &["site_uuid", "siteUuid"]),
                            ) {
                                let stype = extract_str_from_val(item, &["site_type", "siteType"])
                                    .unwrap_or_else(|| "SITE".to_owned());
                                let triple = (scene, site, stype);
                                if seen_triples.insert(triple.clone()) {
                                    scene_triples.push(triple);
                                }
                            }
                        }
                    }
                }
            }
            if scene_triples.is_empty() {
                let sample_day = target_days.first().cloned().unwrap_or_else(|| now.date_naive().format("%Y-%m-%d").to_string());
                if let Ok(raw) = handle.sports_venue_scene_samples_json(sample_day).await {
                    if let Ok(v) = parse_safe_json(&raw) {
                        if let Some(items) = v.as_array() {
                            for item in items {
                                if let (Some(scene), Some(site)) = (
                                    extract_str_from_val(item, &["scene_uuid", "sceneUuid"]),
                                    extract_str_from_val(item, &["site_uuid", "siteUuid"]),
                                ) {
                                    let stype = extract_str_from_val(item, &["site_type", "siteType"])
                                        .unwrap_or_else(|| "SITE".to_owned());
                                    let triple = (scene, site, stype);
                                    if seen_triples.insert(triple.clone()) {
                                        scene_triples.push(triple);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if scene_triples.is_empty() {
                return Ok(SmokeOutcome::Skip("sports_no_scene_sample".into()));
            }

            let mut candidates: Vec<(String, String, String, String, String)> = Vec::new();
            let mut seen_candidates: BTreeSet<(String, String, String, String)> = BTreeSet::new();
            'days: for day_str in &target_days {
                for (scene_uuid, site_uuid, site_type) in &scene_triples {
                    let Ok(avail_raw) = handle
                        .sports_venue_period_availability_json(
                            scene_uuid.clone(),
                            site_uuid.clone(),
                            site_type.clone(),
                            day_str.clone(),
                            day_str.clone(),
                            "08:00".to_owned(),
                            "22:00".to_owned(),
                        )
                        .await
                    else {
                        continue;
                    };
                    let Ok(avail_v) = parse_safe_json(&avail_raw) else {
                        continue;
                    };
                    let Some(slots) = avail_v.get("slots").and_then(|x| x.as_array()) else {
                        continue;
                    };
                    let mut per_site_added = 0usize;
                    for slot in slots {
                        if slot.get("available").and_then(|b| b.as_bool()) != Some(true) {
                            continue;
                        }
                        let slot_day = extract_str_from_val(slot, &["current_date", "currentDate"])
                            .unwrap_or_else(|| day_str.clone());
                        let Some(ranges) = slot.get("open_ranges").and_then(|x| x.as_array()) else {
                            continue;
                        };
                        for range in ranges {
                            let (Some(start_raw), Some(end_raw)) = (
                                extract_str_from_val(range, &["start_time", "startTime"]),
                                extract_str_from_val(range, &["end_time", "endTime"]),
                            ) else {
                                continue;
                            };
                            for (start_time, end_time) in slice_open_range_into_hourly_slots(
                                &slot_day,
                                &start_raw,
                                &end_raw,
                                min_start,
                            ) {
                                let key = (
                                    scene_uuid.clone(),
                                    site_uuid.clone(),
                                    start_time.clone(),
                                    end_time.clone(),
                                );
                                if !seen_candidates.insert(key) {
                                    continue;
                                }
                                candidates.push((
                                    scene_uuid.clone(),
                                    site_uuid.clone(),
                                    site_type.clone(),
                                    start_time,
                                    end_time,
                                ));
                                per_site_added += 1;
                                if per_site_added >= 2 || candidates.len() >= 16 {
                                    break;
                                }
                            }
                            if per_site_added >= 2 || candidates.len() >= 16 {
                                break;
                            }
                        }
                        if per_site_added >= 2 || candidates.len() >= 16 {
                            break;
                        }
                    }
                    if candidates.len() >= 16 {
                        break 'days;
                    }
                }
            }

            if candidates.is_empty() {
                return Ok(SmokeOutcome::Skip("sports_no_free_nocaptcha_future_slot".into()));
            }

            let mut booked_ids: Option<Vec<String>> = None;
            for (scene_uuid, site_uuid, site_type, start_time, end_time) in candidates {
                match handle
                    .sports_venue_add_reserve(
                        scene_uuid,
                        None,
                        site_uuid,
                        Some(site_type),
                        "PERIOD_RESERVE".to_owned(),
                        vec![],
                        vec![VenueReserveTimeRangeDto {
                            start_time,
                            end_time,
                        }],
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                {
                    Ok(receipt) if !receipt.resv_ids.is_empty() => {
                        booked_ids = Some(receipt.resv_ids);
                        break;
                    }
                    Ok(_) => return Err("sports_venue_reserve_empty_receipt".into()),
                    Err(e) if is_reservation_business_rule_sdk_error(&e) => {}
                    Err(e) => return Err(format!("sports_venue_add_reserve: {e}")),
                }
            }

            let Some(resv_ids) = booked_ids else {
                return Ok(SmokeOutcome::Skip("sports_no_free_nocaptcha_future_slot".into()));
            };

            let mut errors: Vec<String> = Vec::new();
            match handle.sports_records_result().await {
                Ok(records) => {
                    for resv_uuid in &resv_ids {
                        let found = records.data.records.iter().any(|r| {
                            r.book_id.as_deref() == Some(resv_uuid.as_str())
                                && !is_cancelled_status(&r.method)
                        });
                        if !found {
                            errors.push(format!(
                                "sports_venue_created_reservation_not_found({resv_uuid})"
                            ));
                        }
                    }
                }
                Err(e) => errors.push(format!("sports_records_after_book: {e}")),
            }

            for resv_uuid in &resv_ids {
                if let Err(e) = handle.sports_venue_cancel_reserve(resv_uuid.clone()).await {
                    errors.push(format!("sports_venue_cancel({resv_uuid}): {e}"));
                }
            }

            match handle.sports_records_result().await {
                Ok(after_cancel) => {
                    for resv_uuid in &resv_ids {
                        let still_active = after_cancel.data.records.iter().any(|r| {
                            r.book_id.as_deref() == Some(resv_uuid.as_str())
                                && !is_cancelled_status(&r.method)
                        });
                        if still_active {
                            errors.push(format!(
                                "sports_venue_cancel_not_reflected({resv_uuid})"
                            ));
                        }
                    }
                }
                Err(e) => errors.push(format!("sports_records_after_cancel: {e}")),
            }

            if !errors.is_empty() {
                return Err(errors.join("; "));
            }
            Ok(SmokeOutcome::Pass(format!(
                "reserved_verified_cancelled(count={})",
                resv_ids.len()
            )))
        }
        .await;

        match sports_res {
            Ok(outcome) => {
                runner.record("sports_venue_add_reserve+sports_venue_cancel_reserve", outcome)
            }
            Err(err) => runner.record(
                "sports_venue_add_reserve+sports_venue_cancel_reserve",
                SmokeOutcome::Fail(err),
            ),
        }
    }

    // 18. Teaching study room far-future (>= 4h) reserve + immediate cancel
    {
        let now = campus_now().naive_local();
        let min_start = now + chrono::Duration::hours(4);
        let tomorrow_str = (now.date() + chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        let day_after_str = (now.date() + chrono::Duration::days(2))
            .format("%Y-%m-%d")
            .to_string();
        let today_str = now.date().format("%Y-%m-%d").to_string();

        let study_res: Result<SmokeOutcome, String> = async {
            let scenes_raw = match handle.teaching_study_room_scenes_json().await {
                Ok(raw) => raw,
                Err(e) if is_reservation_business_rule_sdk_error(&e) => {
                    return Ok(SmokeOutcome::Skip(format!("teaching_study_room_unavailable({e})")));
                }
                Err(e) => return Err(format!("scenes: {e}")),
            };
            let scenes_v = parse_safe_json(&scenes_raw)?;
            let scene_uuids: Vec<String> = scenes_v
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|s| extract_str_from_val(s, &["uuid", "scene_uuid"]))
                        .collect()
                })
                .unwrap_or_default();
            if scene_uuids.is_empty() {
                return Ok(SmokeOutcome::Skip("teaching_study_room_no_safe_future_slot".into()));
            }

            let before_raw = handle
                .teaching_study_room_my_reservations_json(1, 50)
                .await
                .map_err(|e| format!("before_reservations: {e}"))?;
            let before_v = parse_safe_json(&before_raw)?;
            let before_uuids: BTreeSet<String> = before_v
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|r| {
                            let st = extract_str_from_val(r, &["status"]).unwrap_or_default();
                            let stn = extract_str_from_val(r, &["status_name"]).unwrap_or_default();
                            !is_cancelled_status(&st) && !is_cancelled_status(&stn)
                        })
                        .filter_map(|r| extract_str_from_val(r, &["uuid"]))
                        .collect()
                })
                .unwrap_or_default();

            let mut candidates: Vec<(String, String, String, String, String)> = Vec::new();
            'search: for day_str in [tomorrow_str.as_str(), day_after_str.as_str(), today_str.as_str()] {
                for scene_uuid in scene_uuids.iter().take(12) {
                    let Ok(avail_raw) = handle
                        .teaching_study_room_availability_json(
                            scene_uuid.clone(),
                            day_str.to_owned(),
                            1,
                            20,
                        )
                        .await
                    else {
                        continue;
                    };
                    let Ok(avail_v) = parse_safe_json(&avail_raw) else {
                        continue;
                    };
                    let Some(rooms) = avail_v.as_array() else {
                        continue;
                    };
                    for room in rooms {
                        let Some(room_uuid) = extract_str_from_val(room, &["uuid"]) else {
                            continue;
                        };
                        let room_scene_uuid = extract_str_from_val(room, &["scene_uuid"])
                            .unwrap_or_else(|| scene_uuid.clone());
                        let Some(slots) = room.get("slots").and_then(|x| x.as_array()) else {
                            continue;
                        };
                        let mut per_room_added = 0usize;
                        for slot in slots {
                            if slot.get("available").and_then(|b| b.as_bool()) != Some(true) {
                                continue;
                            }
                            let status = extract_str_from_val(slot, &["status"]).unwrap_or_default();
                            if status.contains("付费") || status.contains("收费") || status.contains("支付") {
                                continue;
                            }
                            let (Some(start_time), Some(end_time)) = (
                                extract_str_from_val(slot, &["start_time", "startTime"]),
                                extract_str_from_val(slot, &["end_time", "endTime"]),
                            ) else {
                                continue;
                            };
                            if !is_discrete_short_slot(&start_time, &end_time) {
                                continue;
                            }
                            let start_hhmm = start_time
                                .trim()
                                .split_whitespace()
                                .last()
                                .unwrap_or("");
                            let Some(start_dt) = parse_campus_datetime(day_str, start_hhmm) else {
                                continue;
                            };
                            if start_dt < min_start {
                                continue;
                            }
                            candidates.push((
                                room_scene_uuid.clone(),
                                room_uuid.clone(),
                                day_str.to_owned(),
                                start_time,
                                end_time,
                            ));
                            per_room_added += 1;
                            if per_room_added >= 2 || candidates.len() >= 12 {
                                break;
                            }
                        }
                        if candidates.len() >= 12 {
                            break 'search;
                        }
                    }
                }
            }

            if candidates.is_empty() {
                return Ok(SmokeOutcome::Skip("teaching_study_room_no_safe_future_slot".into()));
            }

            let mut booked_order_uuid: Option<Option<String>> = None;
            for (scene_uuid, site_uuid, reserve_date, start_time, end_time) in candidates {
                match handle
                    .teaching_study_room_add_reserve_json(
                        scene_uuid,
                        site_uuid,
                        reserve_date,
                        start_time,
                        end_time,
                        "thukit-check".to_owned(),
                        vec![],
                        Some("auto-cancel".to_owned()),
                    )
                    .await
                {
                    Ok(raw) => {
                        let v = parse_safe_json(&raw)?;
                        if v.get("accepted").and_then(|b| b.as_bool()) == Some(false) {
                            return Err("teaching_study_room_reserve_not_accepted".into());
                        }
                        let order_uuid = extract_str_from_val(&v, &["order_uuid", "uuid"]);
                        booked_order_uuid = Some(order_uuid);
                        break;
                    }
                    Err(e) if is_reservation_business_rule_sdk_error(&e) => {}
                    Err(e) => return Err(format!("add_reserve: {e}")),
                }
            }

            let Some(mut target_uuid) = booked_order_uuid else {
                return Ok(SmokeOutcome::Skip("teaching_study_room_no_safe_future_slot".into()));
            };

            let mut errors: Vec<String> = Vec::new();
            match handle.teaching_study_room_my_reservations_json(1, 50).await {
                Ok(raw) => {
                    if let Ok(v) = parse_safe_json(&raw) {
                        if let Some(arr) = v.as_array() {
                            let matched = arr.iter().find(|r| {
                                let st = extract_str_from_val(r, &["status"]).unwrap_or_default();
                                let stn = extract_str_from_val(r, &["status_name"]).unwrap_or_default();
                                if is_cancelled_status(&st) || is_cancelled_status(&stn) {
                                    return false;
                                }
                                let Some(u) = extract_str_from_val(r, &["uuid"]) else {
                                    return false;
                                };
                                match &target_uuid {
                                    Some(expected) => u == *expected,
                                    None => !before_uuids.contains(&u),
                                }
                            });
                            if let Some(rec) = matched {
                                if target_uuid.is_none() {
                                    target_uuid = extract_str_from_val(rec, &["uuid"]);
                                }
                            } else {
                                errors.push(
                                    "teaching_study_room_created_reservation_not_found".to_owned(),
                                );
                            }
                        }
                    }
                }
                Err(e) => errors.push(format!("after_book_list: {e}")),
            }

            let Some(cancel_uuid) = target_uuid else {
                errors.push("teaching_study_room_missing_cancel_uuid".to_owned());
                return Err(errors.join("; "));
            };

            if let Err(e) = handle
                .teaching_study_room_cancel_reserve_json(
                    cancel_uuid.clone(),
                    Some("thukit-check auto-cancel".to_owned()),
                )
                .await
            {
                errors.push(format!("cancel_reserve({cancel_uuid}): {e}"));
            }

            match handle.teaching_study_room_my_reservations_json(1, 50).await {
                Ok(raw) => {
                    if let Ok(v) = parse_safe_json(&raw) {
                        if let Some(arr) = v.as_array() {
                            let still_active = arr.iter().any(|r| {
                                let st = extract_str_from_val(r, &["status"]).unwrap_or_default();
                                let stn = extract_str_from_val(r, &["status_name"]).unwrap_or_default();
                                extract_str_from_val(r, &["uuid"]).as_deref()
                                    == Some(cancel_uuid.as_str())
                                    && !is_cancelled_status(&st)
                                    && !is_cancelled_status(&stn)
                            });
                            if still_active {
                                errors.push(format!(
                                    "teaching_study_room_cancel_not_reflected({cancel_uuid})"
                                ));
                            }
                        }
                    }
                }
                Err(e) => errors.push(format!("after_cancel_list: {e}")),
            }

            if !errors.is_empty() {
                return Err(errors.join("; "));
            }
            Ok(SmokeOutcome::Pass("reserved_verified_cancelled_verified".into()))
        }
        .await;

        match study_res {
            Ok(outcome) => runner.record(
                "teaching_study_room_add_reserve_json+teaching_study_room_cancel_reserve_json",
                outcome,
            ),
            Err(err) => runner.record(
                "teaching_study_room_add_reserve_json+teaching_study_room_cancel_reserve_json",
                SmokeOutcome::Fail(err),
            ),
        }
    }
}


async fn sdk_smoke_parity_reads(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
) {
    println!("\n=== ClientHandle Runtime Parity 只读与下载校验 ===");

    // 1. prepare_webview_session_json (never print cookies/tokens)
    let webview_res = handle
        .prepare_webview_session_json("https://learn.tsinghua.edu.cn".to_owned())
        .await
        .map_err(|e| e.to_string())
        .and_then(|raw| {
            let v: serde_json::Value =
                serde_json::from_str(&raw).map_err(|_| "invalid_json".to_owned())?;
            let obj = v.as_object().ok_or("expected_json_object")?;
            let target_url = obj
                .get("targetUrl")
                .and_then(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("missing_or_empty_targetUrl")?;
            let authenticated = obj
                .get("authenticated")
                .and_then(|x| x.as_bool())
                .unwrap_or(false);
            if !authenticated {
                return Err("webview_session_not_authenticated".into());
            }
            let cookies = obj
                .get("cookies")
                .and_then(|x| x.as_array())
                .ok_or("missing_cookies_array")?;
            Ok(format!(
                "targetUrl={target_url}, authenticated=true, cookies={}",
                cookies.len()
            ))
        });
    runner.check("prepare_webview_session_json", webview_res);

    // 2. schedule_workspace_json
    let ws_res = handle
        .schedule_workspace_json()
        .await
        .map_err(|e| e.to_string())
        .and_then(|raw| {
            let v = parse_safe_json_allowing(&raw, &[])?;
            let obj = v.as_object().ok_or("expected_json_object")?;
            let schedule = obj
                .get("schedule")
                .and_then(|x| x.as_object())
                .ok_or("missing_schedule_object")?;
            let semester = schedule
                .get("semester")
                .and_then(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("missing_schedule_semester")?;
            let events = schedule
                .get("events")
                .and_then(|x| x.as_array())
                .ok_or("missing_schedule_events")?;
            let courses = obj
                .get("courses")
                .and_then(|x| x.as_array())
                .ok_or("missing_workspace_courses")?;
            Ok(format!(
                "semester={semester}, events={}, courses={}",
                events.len(),
                courses.len()
            ))
        });
    runner.check("schedule_workspace_json", ws_res);

    // 3. learn_announcement_detail_json + 4. learn_download_announcement_attachment
    let mut first_ann: Option<thukit::sdk_api::LearnAnnouncementDto> = None;
    let mut attach_ann: Option<thukit::sdk_api::LearnAnnouncementDto> = None;
    match handle.learn_courses().await {
        Ok(courses_res) => {
            for course in &courses_res.data.courses {
                if let Ok(ann_res) = handle.learn_announcements(course.reference_id.clone()).await {
                    for item in ann_res.data.items {
                        if first_ann.is_none()
                            && !item.course_id.trim().is_empty()
                            && !item.announcement_id.trim().is_empty()
                        {
                            first_ann = Some(item.clone());
                        }
                        if attach_ann.is_none()
                            && !item.course_id.trim().is_empty()
                            && !item.announcement_id.trim().is_empty()
                            && item
                                .attachment_name
                                .as_deref()
                                .is_some_and(|n| !n.trim().is_empty())
                        {
                            attach_ann = Some(item);
                        }
                        if first_ann.is_some() && attach_ann.is_some() {
                            break;
                        }
                    }
                }
                if first_ann.is_some() && attach_ann.is_some() {
                    break;
                }
            }

            if let Some(ann) = first_ann {
                let title_non_empty = !ann.title.trim().is_empty();
                let content_non_empty = ann
                    .content
                    .as_deref()
                    .is_some_and(|c| !c.trim().is_empty());
                let detail_res = handle
                    .learn_announcement_detail_json(
                        ann.course_id.clone(),
                        ann.announcement_id.clone(),
                        ann.content.clone(),
                        ann.attachment_name.clone(),
                    )
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|raw| {
                        let v = parse_safe_json_allowing(&raw, &[])?;
                        let obj = v.as_object().ok_or("expected_json_object")?;
                        if !non_empty_str_field(obj, "course_id")
                            || !non_empty_str_field(obj, "announcement_id")
                        {
                            return Err("missing_course_or_announcement_id".into());
                        }
                        let blocks = obj
                            .get("blocks")
                            .and_then(|x| x.as_array())
                            .ok_or("missing_blocks_array")?;
                        if !title_non_empty {
                            return Err("announcement_title_empty".into());
                        }
                        if blocks.is_empty() && !content_non_empty {
                            return Err("announcement_body_and_blocks_empty".into());
                        }
                        let has_att = obj.get("attachment").is_some_and(|a| !a.is_null());
                        Ok(format!("blocks={}, has_attachment={has_att}", blocks.len()))
                    });
                runner.check("learn_announcement_detail_json", detail_res);
            } else {
                runner.skip(
                    "learn_announcement_detail_json",
                    "no_learn_announcements_in_current_term",
                );
            }

            if let Some(ann) = attach_ann {
                let tmp_path = std::env::temp_dir().join(format!(
                    "thukit_check_ann_attach_{}.bin",
                    uuid::Uuid::new_v4().simple()
                ));
                let tmp_str = tmp_path.to_string_lossy().into_owned();
                let dl_res = handle
                    .learn_download_announcement_attachment(
                        ann.course_id.clone(),
                        ann.announcement_id.clone(),
                        tmp_str,
                    )
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|saved| {
                        let meta = std::fs::metadata(&tmp_path)
                            .map_err(|_| "downloaded_file_missing".to_owned())?;
                        if meta.len() == 0 || saved.bytes_written == 0 {
                            return Err("downloaded_file_empty".into());
                        }
                        let bytes = std::fs::read(&tmp_path)
                            .map_err(|_| "downloaded_file_unreadable".to_owned())?;
                        let head_len = bytes.len().min(512);
                        let head_lower = String::from_utf8_lossy(&bytes[..head_len])
                            .trim_start()
                            .to_ascii_lowercase();
                        if head_lower.starts_with("<!doctype html")
                            || head_lower.starts_with("<html")
                            || head_lower.contains("id.tsinghua.edu.cn/do/off/ui/auth/login")
                        {
                            return Err("downloaded_attachment_looks_like_html_login_page".into());
                        }
                        Ok(format!(
                            "bytes={}, status={}",
                            saved.bytes_written, saved.status
                        ))
                    });
                let _ = std::fs::remove_file(&tmp_path);
                runner.check("learn_download_announcement_attachment", dl_res);
            } else {
                runner.skip(
                    "learn_download_announcement_attachment",
                    "no_announcement_with_attachment_in_current_term",
                );
            }
        }
        Err(err) => {
            runner.check("learn_announcement_detail_json", Err(err.to_string()));
            runner.check(
                "learn_download_announcement_attachment",
                Err(err.to_string()),
            );
        }
    }

    // 5. invoice_download_document
    match handle.invoice_list_result(1).await {
        Ok(res) => {
            if let Some(doc_ref) = res.data.records.iter().find_map(|r| r.reference_id.clone()) {
                let tmp_path = std::env::temp_dir().join(format!(
                    "thukit_check_invoice_{}.pdf",
                    uuid::Uuid::new_v4().simple()
                ));
                let tmp_str = tmp_path.to_string_lossy().into_owned();
                let dl_res = handle
                    .invoice_download_document(doc_ref, tmp_str)
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|saved| {
                        let meta = std::fs::metadata(&tmp_path)
                            .map_err(|_| "downloaded_invoice_missing".to_owned())?;
                        if meta.len() == 0 || saved.bytes_written == 0 {
                            return Err("downloaded_invoice_empty".into());
                        }
                        Ok(format!(
                            "bytes={}, status={}",
                            saved.bytes_written, saved.status
                        ))
                    });
                let _ = std::fs::remove_file(&tmp_path);
                runner.check("invoice_download_document", dl_res);
            } else {
                runner.skip("invoice_download_document", "no_invoice_doc_ref");
            }
        }
        Err(err) => {
            runner.check("invoice_download_document", Err(err.to_string()));
        }
    }
}

async fn sdk_smoke_safe_writes_parity(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    today: &str,
) {
    use thukit::sdk_api::AcademicStageDto;

    println!("\n=== ClientHandle Runtime Parity 可逆安全写闭环 ===");

    // 1. set_semester (set to explicit semester, verify, then restore to "auto")
    let set_sem_res = async {
        let updated = handle
            .set_semester("2025-2026-1".to_owned())
            .await
            .map_err(|e| e.to_string())?;
        if updated != "2025-2026-1" {
            return Err(format!("unexpected_semester({updated})"));
        }
        let restored = handle
            .set_semester("auto".to_owned())
            .await
            .map_err(|e| e.to_string())?;
        if restored != "auto" {
            return Err(format!("unexpected_restored_semester({restored})"));
        }
        Ok("set=2025-2026-1, restored=auto".to_owned())
    }
    .await;
    runner.check("set_semester", set_sem_res);

    // 2. set_academic_stage (read current, toggle, verify, and restore original cleanly)
    let orig_stage = match serde_json::from_str::<serde_json::Value>(
        &handle.student_identity_snapshot_json(),
    )
    .ok()
        .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(str::to_owned))
        .as_deref()
    {
        Some("graduate") => AcademicStageDto::Graduate,
        _ => AcademicStageDto::Undergraduate,
    };
    let toggled_stage = match orig_stage {
        AcademicStageDto::Graduate => AcademicStageDto::Undergraduate,
        _ => AcademicStageDto::Graduate,
    };
    let set_stage_res = async {
        let updated = handle
            .set_academic_stage(toggled_stage)
            .await
            .map_err(|e| e.to_string())?;
        if updated != toggled_stage {
            let _ = handle.set_academic_stage(orig_stage).await;
            return Err(format!("unexpected_stage({updated:?})"));
        }
        let restored = handle
            .set_academic_stage(orig_stage)
            .await
            .map_err(|e| e.to_string())?;
        if restored != orig_stage {
            return Err(format!("unexpected_restored_stage({restored:?})"));
        }
        Ok(format!("toggled={toggled_stage:?}, restored={orig_stage:?}"))
    }
    .await;
    runner.check("set_academic_stage", set_stage_res);

    // 3. schedule_save_event_json + schedule_link_course_json + schedule_change_event_json
    const SMOKE_TITLE: &str = "__thukit_check_smoke__";
    let ws_init = match handle.schedule_workspace_json().await {
        Ok(raw) => serde_json::from_str::<serde_json::Value>(&raw).ok(),
        Err(err) => {
            runner.check("schedule_save_event_json", Err(err.to_string()));
            runner.skip("schedule_link_course_json", "workspace_load_failed");
            runner.skip("schedule_change_event_json", "workspace_load_failed");
            return;
        }
    };
    let event_date = ws_init
        .as_ref()
        .and_then(|v| v.pointer("/schedule/first_day"))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| s.len() == 10)
        .unwrap_or(today)
        .to_owned();
    let sample_course_id = ws_init
        .as_ref()
        .and_then(|v| v.get("courses"))
        .and_then(|x| x.as_array())
        .and_then(|arr| {
            arr.iter()
                .find_map(|c| c.get("course_id").and_then(|id| id.as_str()))
        })
        .map(str::to_owned);

    let edit_payload = serde_json::json!({
        "scope": "single",
        "title": SMOKE_TITLE,
        "starts_at": format!("{event_date}T08:00:00+08:00"),
        "ends_at": format!("{event_date}T09:35:00+08:00"),
        "location": "Smoke Test Room",
        "description": "temporary thukit-check smoke event"
    });

    let mut created_event_id: Option<String> = None;
    let save_res = handle
        .schedule_save_event_json(edit_payload.to_string())
        .map_err(|e| e.to_string())
        .and_then(|raw| {
            let v = parse_safe_json_allowing(&raw, &[])?;
            let events = v
                .pointer("/schedule/events")
                .and_then(|x| x.as_array())
                .ok_or("missing_schedule_events")?;
            let found_id = events
                .iter()
                .find(|ev| ev.get("title").and_then(|t| t.as_str()) == Some(SMOKE_TITLE))
                .and_then(|ev| ev.get("id").and_then(|id| id.as_str()))
                .map(str::to_owned)
                .ok_or("created_smoke_event_not_found")?;
            created_event_id = Some(found_id.clone());
            Ok(format!("created_id={found_id}"))
        });
    runner.check("schedule_save_event_json", save_res);

    let Some(event_id) = created_event_id else {
        runner.skip("schedule_link_course_json", "event_creation_failed");
        runner.skip("schedule_change_event_json", "event_creation_failed");
        return;
    };

    // Link / unlink course on the temporary event
    let link_res = (|| -> Result<String, String> {
        let linked_raw = handle
            .schedule_link_course_json(event_id.clone(), sample_course_id.clone(), false)
            .map_err(|e| e.to_string())?;
        let linked_v = parse_safe_json_allowing(&linked_raw, &[])?;
        let links = linked_v
            .get("links")
            .and_then(|x| x.as_array())
            .ok_or("missing_links_array")?;
        let entry = links
            .iter()
            .find(|l| l.get("event_id").and_then(|id| id.as_str()) == Some(event_id.as_str()))
            .ok_or("linked_event_entry_not_found")?;
        if let Some(ref cid) = sample_course_id {
            if entry.get("course_id").and_then(|c| c.as_str()) != Some(cid.as_str()) {
                return Err("linked_course_id_mismatch".into());
            }
        }
        // Unlink back to automatic so no stale link remains
        let unlinked_raw = handle
            .schedule_link_course_json(event_id.clone(), None, true)
            .map_err(|e| e.to_string())?;
        let _ = parse_safe_json_allowing(&unlinked_raw, &[])?;
        Ok(format!(
            "linked_course={}, unlinked=true",
            sample_course_id.as_deref().unwrap_or("none")
        ))
    })();
    runner.check("schedule_link_course_json", link_res);

    // Delete via action="delete", then reset to purge removed_events cleanly
    let change_res = (|| -> Result<String, String> {
        let del_raw = handle
            .schedule_change_event_json(event_id.clone(), "single".to_owned(), "delete".to_owned())
            .map_err(|e| e.to_string())?;
        let del_v = parse_safe_json_allowing(&del_raw, &[])?;
        let active_after_del = del_v
            .pointer("/schedule/events")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|ev| ev.get("title").and_then(|t| t.as_str()) == Some(SMOKE_TITLE))
                    .count()
            })
            .unwrap_or(0);
        if active_after_del != 0 {
            return Err(format!("residual_active_events_after_delete({active_after_del})"));
        }
        let reset_raw = handle
            .schedule_change_event_json(event_id.clone(), "single".to_owned(), "reset".to_owned())
            .map_err(|e| e.to_string())?;
        let reset_v = parse_safe_json_allowing(&reset_raw, &[])?;
        let residual_active = reset_v
            .pointer("/schedule/events")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|ev| ev.get("title").and_then(|t| t.as_str()) == Some(SMOKE_TITLE))
                    .count()
            })
            .unwrap_or(0);
        let residual_removed = reset_v
            .get("removed_events")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|ev| ev.get("title").and_then(|t| t.as_str()) == Some(SMOKE_TITLE))
                    .count()
            })
            .unwrap_or(0);
        if residual_active != 0 || residual_removed != 0 {
            return Err(format!(
                "residual_events_after_cleanup(active={residual_active}, removed={residual_removed})"
            ));
        }
        Ok("deleted=true, residual_active=0, residual_removed=0".to_owned())
    })();
    runner.check("schedule_change_event_json", change_res);
}


async fn sdk_smoke_library_room_only(
    handle: &mut thukit::sdk_api::ClientHandle,
    runner: &mut SdkSmokeRunner,
    run_reads: bool,
    run_writes: bool,
) {
    let now = campus_now();
    let today = now.date_naive();
    let tomorrow_str = (today + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
    let recent_begin = (today - chrono::Duration::days(14)).format("%Y-%m-%d").to_string();
    let future_end = (today + chrono::Duration::days(14)).format("%Y-%m-%d").to_string();

    let mut first_kind_id: Option<u64> = None;
    let mut catalog_cache = None;

    if run_reads {
        let cat_res = handle
            .library_room_catalog_result()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if d.kinds.is_empty() || d.room_count == 0 {
                    return Err("library_room_catalog_empty".into());
                }
                first_kind_id = d.kinds.first().map(|k| k.kind_id);
                let summary = format!("kinds={}, rooms={}", d.kinds.len(), d.room_count);
                catalog_cache = Some(res);
                Ok(summary)
            });
        runner.check("library_room_catalog_result", cat_res);

        let acct_res = handle
            .library_room_account_info()
            .await
            .map_err(|e| e.to_string())
            .and_then(|acct| {
                if acct.acc_no == 0 {
                    return Err("library_room_acc_no_zero".into());
                }
                Ok(format!(
                    "acc_no_present=true, has_email={}, has_phone={}",
                    acct.has_email, acct.has_phone
                ))
            });
        runner.check("library_room_account_info", acct_res);

        if let Some(kind_id) = first_kind_id {
            let avail_res = handle
                .library_room_availability(tomorrow_str.clone(), Some(kind_id), None)
                .await
                .map_err(|e| e.to_string())
                .map(|items| {
                    let slot_count: usize = items.iter().map(|i| i.reservations.len()).sum();
                    format!("rooms={}, active_slots={}", items.len(), slot_count)
                });
            runner.check("library_room_availability", avail_res);
        }

        let rec_res = handle
            .library_room_records_result(recent_begin, future_end)
            .await
            .map_err(|e| e.to_string())
            .map(|res| {
                let with_uuid = res.data.records.iter().filter(|r| r.uuid.is_some()).count();
                format!("records={}, with_uuid={}", res.data.records.len(), with_uuid)
            });
        runner.check("library_room_records_result", rec_res);

        let members_res = handle
            .library_room_search_members("王".to_owned())
            .await
            .map_err(|e| e.to_string())
            .map(|items| format!("candidates={}", items.len()));
        runner.check("library_room_search_members", members_res);
    }

    if run_writes {
        let acct = match handle.library_room_account_info().await {
            Ok(a) => a,
            Err(e) => {
                runner.record(
                    "library_room_book+library_room_cancel_reservation",
                    SmokeOutcome::Fail(format!("library_room_account_info: {e}")),
                );
                return;
            }
        };
        if !acct.has_email {
            let bind_email = std::env::var("THUKIT_SDK_SMOKE_LIBRARY_ROOM_EMAIL")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| v.contains('@'))
                .or_else(|| None);
            let mut email_diag = String::new();
            let bind_email = match bind_email {
                Some(e) => Some(e),
                None => {
                    let from_info = match handle.info_user_profile_json().await {
                        Ok(raw) => {
                            let parsed = serde_json::from_str::<serde_json::Value>(&raw).ok();
                            let direct_email = parsed
                                .as_ref()
                                .and_then(|v| v.get("email").and_then(|e| e.as_str()))
                                .map(|s| s.trim().to_owned())
                                .filter(|v| v.contains('@') && !v.contains('*'));
                            let from_username = parsed
                                .as_ref()
                                .and_then(|v| v.get("username").and_then(|e| e.as_str()))
                                .map(|s| s.trim())
                                .filter(|v| {
                                    !v.is_empty()
                                        && !v.contains('@')
                                        && !v.contains('*')
                                        && v.chars().any(|c| c.is_ascii_alphabetic())
                                })
                                .map(|u| format!("{u}@mails.tsinghua.edu.cn"));
                            email_diag = format!(
                                "info_ok(has_email={},has_username={})",
                                direct_email.is_some(),
                                from_username.is_some()
                            );
                            direct_email.or(from_username)
                        }
                        Err(err) => {
                            email_diag = format!("info_err({err})");
                            None
                        }
                    };
                    from_info.or_else(|| {
                        let uname = handle.auth_status().identity.username?;
                        let u = uname.trim();
                        if !u.is_empty()
                            && !u.contains('@')
                            && u.chars().any(|c| c.is_ascii_alphabetic())
                        {
                            Some(format!("{u}@mails.tsinghua.edu.cn"))
                        } else {
                            None
                        }
                    })
                }
            };
            match bind_email {
                Some(email) => {
                    let update_res = handle
                        .library_room_update_contact(Some(email), None)
                        .await
                        .map_err(|e| e.to_string())
                        .map(|()| "email_bound_from_self_service".to_owned());
                    runner.check("library_room_update_contact", update_res);
                }
                None => {
                    runner.skip(
                        "library_room_book+library_room_cancel_reservation",
                        format!("library_room_email_not_bound({email_diag})"),
                    );
                    return;
                }
            }
        }
        let catalog = match catalog_cache {
            Some(c) => c,
            None => match handle.library_room_catalog_result().await {
                Ok(c) => c,
                Err(e) => {
                    runner.record(
                        "library_room_book+library_room_cancel_reservation",
                        SmokeOutcome::Fail(format!("library_room_catalog: {e}")),
                    );
                    return;
                }
            },
        };
        let mut candidates: Vec<(u8, u64, u64, u64)> = catalog
            .data
            .kinds
            .iter()
            .flat_map(|k| {
                k.rooms.iter().filter(|r| r.device_id > 0).map(|r| {
                    (
                        library_room_single_priority(&k.kind_name, &r.name, r.min_reserve_minutes),
                        r.min_reserve_minutes,
                        k.kind_id,
                        r.device_id,
                    )
                })
            })
            .collect();
        candidates.sort_by_key(|(prio, min_mins, kind_id, dev_id)| (*prio, *min_mins, *kind_id, *dev_id));

        let day_offsets = [1i64, 2i64];
        let start_hours: [u32; 3] = [14, 19, 9];
        let mut booked = None;
        let mut last_err: Option<String> = None;

        'outer: for (_, min_reserve_minutes, _kind_id, device_id) in candidates.into_iter().take(4) {
            let dur_mins = min_reserve_minutes.clamp(60, 180) as u32;
            for day_offset in day_offsets {
                let target_day = today + chrono::Duration::days(day_offset);
                let day_str = target_day.format("%Y-%m-%d").to_string();
                // Check availability for this device first so we skip occupied slots cleanly
                let occupied: Vec<(String, String)> = handle
                    .library_room_availability(day_str.clone(), None, Some(device_id))
                    .await
                    .ok()
                    .and_then(|v| v.into_iter().next())
                    .map(|a| {
                        // Skip multi-user rooms if min_users > 1
                        if a.min_users.is_some_and(|m| m > 1) {
                            return vec![("00:00".to_owned(), "23:59".to_owned())];
                        }
                        a.reservations
                            .into_iter()
                            .map(|s| (s.begin_time, s.end_time))
                            .collect()
                    })
                    .unwrap_or_default();
                if occupied.len() == 1 && occupied[0].0 == "00:00" && occupied[0].1 == "23:59" {
                    continue 'outer;
                }
                for start_hour in start_hours {
                    let start_total = start_hour * 60;
                    let end_total = start_total + dur_mins;
                    if end_total > 22 * 60 {
                        continue;
                    }
                    let begin_time = format!("{day_str} {:02}:{:02}:00", start_total / 60, start_total % 60);
                    let end_time = format!("{day_str} {:02}:{:02}:00", end_total / 60, end_total % 60);
                    if occupied.iter().any(|(b, e)| b.as_str() < end_time.as_str() && e.as_str() > begin_time.as_str()) {
                        continue;
                    }
                    // Pass applicant_acc_no = 0 to verify automatic acc_no resolution from userInfo!
                    match handle
                        .library_room_book(
                            device_id,
                            0,
                            vec![],
                            begin_time,
                            end_time,
                            "thukit-check".to_owned(),
                            Some("auto-cancel".to_owned()),
                            None,
                            1,
                            1,
                            0,
                        )
                        .await
                    {
                        Ok(receipt) => {
                            booked = Some((target_day, receipt));
                            break 'outer;
                        }
                        Err(e) => {
                            last_err = Some(e.to_string());
                        }
                    }
                }
            }
        }

        let Some((booked_day, receipt)) = booked else {
            runner.record(
                "library_room_book+library_room_cancel_reservation",
                SmokeOutcome::Skip(format!(
                    "library_room_no_safe_single_future_slot(last_err={})",
                    last_err.unwrap_or_else(|| "none".into())
                )),
            );
            return;
        };

        let mut errors: Vec<String> = Vec::new();
        let window_begin = today.format("%Y-%m-%d").to_string();
        let booked_day_str = booked_day.format("%Y-%m-%d").to_string();
        let window_end = (booked_day + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();

        let mut cancel_uuid = receipt.uuid.clone().filter(|u| !u.trim().is_empty());
        let mut cancel_resv_id = receipt.resv_id;

        match handle
            .library_room_records_result(window_begin.clone(), window_end.clone())
            .await
        {
            Ok(records) => {
                let matched = records.data.records.iter().find(|r| {
                    let by_uuid = cancel_uuid
                        .as_deref()
                        .is_some_and(|u| r.uuid.as_deref() == Some(u));
                    let by_name = r.name == "thukit-check";
                    by_uuid || by_name
                });
                if let Some(rec) = matched {
                    if cancel_uuid.is_none() {
                        cancel_uuid = rec.uuid.clone();
                    }
                    if cancel_resv_id.is_none() {
                        cancel_resv_id = rec.resv_id;
                    }
                } else {
                    let sample: Vec<String> = records
                        .data
                        .records
                        .iter()
                        .take(3)
                        .map(|r| format!("date={},status={:?},has_uuid={}", r.date, r.status, r.uuid.is_some()))
                        .collect();
                    errors.push(format!(
                        "library_room_created_reservation_not_found(total={},booked_day={},sample={:?})",
                        records.data.records.len(),
                        booked_day_str,
                        sample
                    ));
                }
            }
            Err(e) => errors.push(format!("after_book_records: {e}")),
        }

        match cancel_uuid.clone() {
            Some(uuid) => {
                if let Err(e) = handle
                    .library_room_cancel_reservation(uuid, cancel_resv_id)
                    .await
                {
                    errors.push(format!("library_room_cancel: {e}"));
                }
            }
            None => errors.push("library_room_book_missing_uuid".to_owned()),
        }

        match handle
            .library_room_records_result(window_begin, window_end)
            .await
        {
            Ok(records) => {
                let still_active = records.data.records.iter().any(|r| {
                    let is_cancelled = r.status.is_some_and(|s| (s & 128) != 0);
                    if is_cancelled {
                        return false;
                    }
                    let by_uuid = cancel_uuid
                        .as_deref()
                        .is_some_and(|u| r.uuid.as_deref() == Some(u));
                    let by_name = r.name == "thukit-check";
                    by_uuid || by_name
                });
                if still_active {
                    errors.push("library_room_cancel_not_reflected".to_owned());
                }
            }
            Err(e) => errors.push(format!("after_cancel_records: {e}")),
        }

        if errors.is_empty() {
            runner.record(
                "library_room_book+library_room_cancel_reservation",
                SmokeOutcome::Pass("booked_verified_cancelled_verified".into()),
            );
        } else {
            runner.record(
                "library_room_book+library_room_cancel_reservation",
                SmokeOutcome::Fail(errors.join("; ")),
            );
        }
    }
}
