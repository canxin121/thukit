//! Terminal read-only backend verifier.
//! Account and password are read from environment variables; only verification
//! codes (2FA / image captcha) are prompted interactively in the terminal.
#[path = "terminal_check/env_auth.rs"]
mod env_auth;
use env_auth::EnvironmentCredentials;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};
use thukit::{
    api::runtime::{
        cli_validation::{self, CheckSpec, CheckStatus, ReportWriter, UserPrompts},
        create_backend_validation_runtime,
    },
    telemetry::{self, LogConfig, LogSession},
};

struct Options {
    output: PathBuf,
    log: String,
    graduate: bool,
    cases: Vec<String>,
    groups: Vec<String>,
    read_only: bool,
    sdk_smoke: bool,
    retry_report: Option<PathBuf>,
    network: cli_validation::NetworkEnvironment,
    execution: cli_validation::ExecutionOptions,
}

fn print_cases() {
    println!(
        "可用分组（--group）：{}\n",
        cli_validation::VALIDATION_GROUPS.join(", ")
    );
    let specs = cli_validation::all_check_specs();
    println!("全部验收项（共 {} 项，默认包含隔离自清理写操作）：", specs.len());
    for spec in specs {
        let tag = if cli_validation::is_safe_write_case(spec.id) {
            " [隔离写+自动清理]"
        } else {
            ""
        };
        println!("  {:<32} [{:<14}] {}{}", spec.id, spec.service, spec.label, tag);
    }
}

fn usage() {
    println!(
        "ThuKit 后端全量真实验收（含隔离自清理写操作验证）\n\n\
         环境变量（必填，跑纯公开分组 --group public 时可省）：\n  \
           THUKIT_USERNAME          校园统一认证账号（兼容 THYOU_USERNAME）\n  \
           THUKIT_PASSWORD          校园统一认证密码（兼容 THYOU_PASSWORD）\n\
         环境变量（可选，默认复用上方账号密码）：\n  \
           THUKIT_USEREG_USERNAME   网络自助账号\n  \
           THUKIT_USEREG_PASSWORD   网络自助密码\n  \
           THUKIT_WATER_DELIVERY_NO 订水送水号（可选，用于实测 water_user）\n  \
           THUKIT_LOGISTICS_TOKEN   后勤综合服务 Token（可选，或配合 THUKIT_LOGISTICS_PHONE/PASSWORD）\n\n\
         覆盖率与未覆盖原因清单详见：docs/testing-coverage.md\n\n\
         用法：./backend-check.command [选项]\n  \
           --case NAME              仅测试指定项（可重复，自动包含依赖）\n  \
           --group NAME             按业务域分组测试（可重复，如 cloud/mail/info/public/safe_writes）\n  \
           --read-only              仅跑只读项（跳过隔离自清理写闭环）\n  \
           --sdk-smoke              复用已登录会话执行 ClientHandle 端到端冒烟校验\n  \
           --list-cases             列出全部分组与验收项后退出\n  \
           --graduate               学号无法判断时优先按研究生处理\n  \
           --off-campus             校外网络模式（跳过校园网出口检查）\n  \
           --retry-failed FILE      读取旧 report.json，仅复验未通过项\n  \
           --mode app|serial        调度模式（默认 app）\n  \
           --concurrency N          并发入队上限 1–8（默认 4）\n  \
           --log FILTER             日志过滤（默认 info）\n  \
           --output DIR             日志/报告根目录（默认 .local/backend-check）\n\n\
         账号密码直接从环境变量读取；仅在触发二次验证或图片验证码时在终端交互输入。\n\
         云盘 CRUD、邮箱草稿/自发测试信、INFO 点赞切换等写验收均使用隔离临时对象并自动清理，不修改原有数据。"
    );
}

fn parse() -> Result<Option<Options>, &'static str> {
    let mut o = Options {
        output: PathBuf::from(".local/backend-check"),
        log: "info".into(),
        graduate: false,
        cases: vec![],
        groups: vec![],
        read_only: false,
        sdk_smoke: false,
        retry_report: None,
        network: cli_validation::NetworkEnvironment::Unspecified,
        execution: cli_validation::ExecutionOptions::default(),
    };
    let mut concurrency_explicit = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                usage();
                return Ok(None);
            }
            "--list-cases" => {
                print_cases();
                return Ok(None);
            }
            "--graduate" => o.graduate = true,
            "--read-only" => o.read_only = true,
            "--sdk-smoke" => o.sdk_smoke = true,
            "--off-campus" => o.network = cli_validation::NetworkEnvironment::OffCampus,
            "--mode" => {
                o.execution.mode = match args.next().as_deref() {
                    Some("app") => cli_validation::ExecutionMode::App,
                    Some("serial") => cli_validation::ExecutionMode::Serial,
                    _ => return Err("invalid_execution_mode"),
                };
            }
            "--concurrency" => {
                o.execution.concurrency = args
                    .next()
                    .ok_or("missing_concurrency")?
                    .parse()
                    .map_err(|_| "invalid_concurrency")?;
                concurrency_explicit = true;
            }
            "--output" => o.output = PathBuf::from(args.next().ok_or("missing_output")?),
            "--log" => o.log = args.next().ok_or("missing_log_filter")?,
            "--case" => o.cases.push(args.next().ok_or("missing_case")?),
            "--group" => o.groups.push(args.next().ok_or("missing_group")?),
            "--retry-failed" => {
                o.retry_report = Some(PathBuf::from(args.next().ok_or("missing_retry_report")?))
            }
            _ => return Err("unknown_option"),
        }
    }
    if o.execution.mode == cli_validation::ExecutionMode::Serial && !concurrency_explicit {
        o.execution.concurrency = 1;
    }
    o.execution
        .validate()
        .map_err(|_| "invalid_execution_concurrency")?;
    if o.retry_report.is_some() && (!o.cases.is_empty() || !o.groups.is_empty()) {
        return Err("conflicting_retry_mode");
    }
    if o.network == cli_validation::NetworkEnvironment::OffCampus
        && o.cases
            .iter()
            .any(|case| matches!(case.as_str(), "tunet_status" | "tunet_local_status"))
    {
        return Err("conflicting_off_campus_mode");
    }
    if !o.output.is_absolute() {
        o.output = std::env::current_dir()
            .map_err(|_| "working_directory_unavailable")?
            .join(o.output);
    }
    LogConfig::parse(&o.log, false).map_err(|_| "invalid_log_filter")?;
    cli_validation::select_cases_with_options(&o.cases, &o.groups, o.read_only)
        .map_err(|_| "unknown_case_or_group")?;
    Ok(Some(o))
}

struct Console {
    directory: PathBuf,
    captcha: Option<PathBuf>,
    credentials: EnvironmentCredentials,
}

impl UserPrompts for Console {
    fn timing(&mut self, _spec: &CheckSpec, timing: &cli_validation::CaseTiming) {
        use thukit::telemetry::timing::Phase;
        println!(
            "  排队 {:.1}ms · 执行 {:.1}ms · 人工 {:.1}ms · 限流 {:.1}ms · 响应头累计 {:.1}ms · 正文累计 {:.1}ms · {} 次 HTTP",
            timing.queue_wait_us as f64 / 1000.0,
            timing.execution_us as f64 / 1000.0,
            timing.user_input_us as f64 / 1000.0,
            timing.detail.phase_us(Phase::RateLimit) as f64 / 1000.0,
            timing.detail.phase_us(Phase::ResponseHeaders) as f64 / 1000.0,
            timing.detail.phase_us(Phase::ResponseBody) as f64 / 1000.0,
            timing.detail.requests
        );
    }

    fn device_trust_status(&mut self, status: &str) {
        println!(
            "{}",
            match status {
                "saved" => "设备信任：学校已确认登记；以后复用同一终端标识，不保存登录会话。",
                "limit_reached" => {
                    "设备信任：学校提示设备数量达到上限，未新增；没有自动删除其他设备。"
                }
                "rejected" => "设备信任：学校拒绝登记，本次登录仍按实际业务证明继续。",
                _ => "设备信任：登记结果未确认；本次不会重试登记，下次仍可能需要验证码。",
            }
        );
    }

    fn secret(&mut self, label: &'static str) -> Result<String, String> {
        if let Some(result) = self.credentials.secret(label) {
            return result;
        }
        // Interactive input for verification codes (MFA / image captcha).
        let prompt = label
            .replace("（不回显，留空取消）", "（留空取消）")
            .replace("（不回显）", "");
        print!("{prompt}");
        io::stdout().flush().map_err(|_| "terminal_unavailable")?;
        let mut line = String::new();
        if io::stdin()
            .read_line(&mut line)
            .map_err(|_| "terminal_input_unavailable")?
            == 0
        {
            return Err("input_closed".into());
        }
        let value = line.trim_end_matches(['\r', '\n']).trim().to_owned();
        if value.len() > 256 || value.chars().any(char::is_control) {
            return Err("invalid_terminal_input".into());
        }
        Ok(value)
    }

    fn confirm(&mut self, label: &'static str) -> Result<bool, String> {
        match label {
            "确认开始这份计划并在终端交互登录？"
            | "信任此终端设备以减少重复验证？仅保存随机设备标识，不保存密码、验证码或 Cookie；学校仍可要求验证。"
            | "校园卡目标页要求当前账号密码。是否仅为本次校园卡认证输入一次？不会保存或重新登录主账号。"
            | "网络自助需要图片验证码。是否将仅本次临时图片交给系统图片查看器？图片在完成后删除，不进入日志。" => {
                return Ok(true);
            }
            _ => {}
        }
        print!("{label} [y/N] ");
        io::stdout().flush().map_err(|_| "terminal_unavailable")?;
        let mut line = String::new();
        if io::stdin()
            .read_line(&mut line)
            .map_err(|_| "terminal_input_unavailable")?
            == 0
        {
            return Err("input_closed".into());
        }
        Ok(matches!(line.trim(), "y" | "Y" | "yes" | "YES"))
    }

    fn choose_factor(&mut self, methods: &[String]) -> Result<String, String> {
        let allowed = methods
            .iter()
            .filter(|m| matches!(m.as_str(), "wechat" | "mobile" | "sms" | "totp"))
            .collect::<Vec<_>>();
        if allowed.len() != methods.len() || allowed.is_empty() {
            return Err("factor_method_unavailable".into());
        }
        println!("需要二次认证。当前服务提供：");
        for (i, m) in allowed.iter().enumerate() {
            let name = match m.as_str() {
                "wechat" => "企业微信",
                "mobile" | "sms" => "短信",
                "totp" => "动态口令 TOTP",
                _ => unreachable!(),
            };
            println!("  {}. {}", i + 1, name);
        }
        print!("选择方式（1-{}；留空取消）：", allowed.len());
        io::stdout().flush().map_err(|_| "terminal_unavailable")?;
        let mut input = String::new();
        io::stdin()
            .read_line(&mut input)
            .map_err(|_| "terminal_input_unavailable")?;
        let i = input
            .trim()
            .parse::<usize>()
            .map_err(|_| "user_cancelled_factor")?;
        allowed
            .get(i.checked_sub(1).ok_or("factor_selection_invalid")?)
            .map(|s| (*s).clone())
            .ok_or_else(|| "factor_selection_invalid".into())
    }

    fn show_captcha(&mut self, bytes: &[u8], content_type: &str) -> Result<(), String> {
        self.clear_captcha();
        let mime = content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let suffix = match mime.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            _ => return Err("captcha_type_unsupported".into()),
        };
        if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
            return Err("captcha_size_invalid".into());
        }
        let path = self.directory.join(format!(
            ".captcha-{}.{}",
            uuid::Uuid::new_v4().simple(),
            suffix
        ));
        let mut file =
            telemetry::new_private_file(&path).map_err(|_| "captcha_file_unavailable")?;
        self.captcha = Some(path.clone());
        file.write_all(bytes)
            .map_err(|_| "captcha_file_unavailable")?;
        drop(file);
        println!("图片验证码已保存至：{}", path.display());
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&path).status();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(&path).status();
        Ok(())
    }

    fn clear_captcha(&mut self) {
        if let Some(path) = self.captcha.take() {
            let _ = fs::remove_file(path);
        }
    }

    fn progress(&mut self, spec: &CheckSpec, status: CheckStatus, reason: &str) {
        let label = match status {
            CheckStatus::Running => "进行中",
            CheckStatus::Passed => "通过",
            CheckStatus::Failed => "失败",
            CheckStatus::Blocked => "依赖阻塞",
            CheckStatus::Skipped => "跳过",
            CheckStatus::Unverified => "未验证",
            CheckStatus::Interrupted => "中断",
            CheckStatus::Pending => "未开始",
        };
        println!("[{label}][{}] {} — {}", spec.service, spec.label, reason);
        if reason == "tunet_address_mismatch" {
            println!(
                "  校园网返回的在线地址与本机活动物理网卡 IPv4 不同；NAT 或其他设备会话可能造成此情况。本项未证明，未自动换 IP 或执行校园网登录。"
            );
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.clear_captcha();
    }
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
            if reason == "conflicting_off_campus_mode" {
                eprintln!(
                    "--off-campus 不能与 --case tunet_status 合用；检查校园网出口时请省略 --off-campus。"
                );
            } else if matches!(
                reason.as_str(),
                "environment_credentials_invalid" | "environment_credentials_missing"
            ) {
                eprintln!(
                    "缺少或无效的环境变量凭证（{reason}）：请先设置 THUKIT_USERNAME 和 THUKIT_PASSWORD（可选 THUKIT_USEREG_USERNAME / THUKIT_USEREG_PASSWORD）。"
                );
            } else {
                eprintln!("验证器停止（{reason}）：请检查参数、日志或 report.json。");
            }
            ExitCode::from(2)
        }
    }
}

fn entry() -> Result<u8, String> {
    let Some(mut o) = parse().map_err(str::to_owned)? else {
        return Ok(0);
    };
    if o.sdk_smoke {
        return run_sdk_smoke();
    }
    let selected = if let Some(path) = &o.retry_report {
        let (selected, graduate) = match cli_validation::retry_plan_including_usereg(path, true) {
            Ok(plan) => plan,
            Err(reason) if reason == "retry_report_has_no_unfinished_cases" => {
                println!(
                    "旧报告所含项目均已通过；没有开始新的登录或测试。"
                );
                return Ok(0);
            }
            Err(reason) => return Err(reason),
        };
        if o.graduate && !graduate {
            return Err("retry_profile_conflict".into());
        }
        o.graduate = graduate;
        println!("失败复验：只选取未通过项及本轮必要依赖。");
        selected
    } else {
        cli_validation::select_cases_with_options(&o.cases, &o.groups, o.read_only)?
    };

    // SAFETY: synchronous entry before logger and Tokio runtime threads exist.
    let requires_auth = selected.contains("identity_session") || selected.contains("usereg_session");
    let credentials = if requires_auth {
        unsafe { EnvironmentCredentials::take_from_process() }.map_err(str::to_owned)?
    } else {
        let _ = unsafe { EnvironmentCredentials::take_from_process() };
        EnvironmentCredentials::empty()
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
    let mut console = Console {
        directory: run_dir.clone(),
        captcha: None,
        credentials,
    };

    let mut logging = LogSession::start(
        &run_dir.join("logs"),
        LogConfig::parse(&o.log, false).map_err(str::to_owned)?,
    )
    .map_err(|_| "log_init_failed")?;
    tracing::dispatcher::set_global_default(logging.dispatch.clone())
        .map_err(|_| "logger_already_configured")?;
    let mut report = ReportWriter::new(
        run_dir.join("report.json"),
        logging.run_id.clone(),
        &selected,
        o.graduate,
    )?;
    report.set_network_environment(o.network)?;
    if let Some(path) = &o.retry_report {
        report.set_previous_report(path)?;
    }
    println!(
        "脱敏日志：{}\n结果报告：{}",
        logging.directory.display(),
        run_dir.join("report.json").display()
    );
    tracing::info!(
        target: "thukit::validation",
        event = "run_started",
        total = selected.len() as u64
    );

    let mut runtime = create_backend_validation_runtime(
        "auto".into(),
        o.graduate,
        std::env::current_dir()
            .map_err(|_| "terminal_workdir_unavailable")?
            .join(".local")
            .join("backend-check-device")
            .join("unused-cache.json")
            .to_string_lossy()
            .into_owned(),
    )?;
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "executor_unavailable")?;
    let result = executor.block_on(async {
        tokio::select! {
            biased;
            _ = tokio::signal::ctrl_c() => Err("user_interrupted".to_owned()),
            result = Box::pin(cli_validation::run_with_options(
                &mut runtime,
                &mut console,
                &mut report,
                true,
                o.execution,
            )) => result,
        }
    });
    console.clear_captcha();
    if result.is_err() {
        report.interrupted()?;
    }
    let mut code = if result
        .as_ref()
        .err()
        .is_some_and(|reason| reason == "user_interrupted")
    {
        130
    } else if result.is_err() {
        2
    } else {
        report.exit_code()
    };
    if result.is_err() {
        tracing::error!(
            target: "thukit::validation",
            event = "run_stopped",
            reason = "interrupted_or_output_failure"
        );
    }
    tracing::info!(
        target: "thukit::validation",
        event = "run_finished",
        outcome = if code == 0 { "completed" } else { "incomplete" },
        request_count = report.report.request_count
    );
    logging.flush();
    if !logging.healthy() {
        code = 2;
        eprintln!("日志写入不完整，退出码 2；报告不等于完整诊断证据。");
    }
    report.report.logging_complete = Some(logging.healthy());
    report.finish()?;
    cli_validation::write_markdown(&report.report, &run_dir.join("report.md"))?;
    cli_validation::write_timings_csv(&report.report, &run_dir.join("timings.csv"))?;
    if let Some(summary) = &report.report.execution {
        println!(
            "测速：总墙钟 {:.3}s，人工交互 {:.3}s，排除交互 {:.3}s；入队峰值 {}，Runtime 执行峰值 {}。",
            summary.total_wall_us as f64 / 1_000_000.0,
            summary.user_input_us as f64 / 1_000_000.0,
            summary.active_wall_us as f64 / 1_000_000.0,
            summary.max_submitted,
            summary.max_runtime_executing
        );
        println!(
            "报告检查点：{} 次写入，{:.3}ms（已包含在总墙钟）。",
            summary.checkpoint_write_count,
            summary.checkpoint_write_us as f64 / 1000.0
        );
    }
    let passed = report
        .report
        .cases
        .values()
        .filter(|r| r.status == CheckStatus::Passed)
        .count();
    let skipped = report
        .report
        .cases
        .values()
        .filter(|r| matches!(r.status, CheckStatus::Skipped | CheckStatus::Unverified))
        .count();
    println!(
        "\n验收结束：{} 本轮通过，{} 未验证/旧跳过，其余请查看报告。退出码 {}。\n{}",
        passed,
        skipped,
        code,
        run_dir.join("report.md").display()
    );
    drop(runtime);
    drop(lock);
    Ok(code)
}

fn find_sensitive_json_key(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                let is_sensitive = [
                    "cookie",
                    "password",
                    "passwd",
                    "secret",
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
                    || matches!(lower.as_str(), "token" | "session" | "sid");
                if is_sensitive {
                    return Some(k.clone());
                }
                if let Some(nested) = find_sensitive_json_key(v) {
                    return Some(nested);
                }
            }
            None
        }
        serde_json::Value::Array(items) => items.iter().find_map(find_sensitive_json_key),
        _ => None,
    }
}

fn parse_safe_json(raw: &str) -> Result<serde_json::Value, String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid_json: {e}"))?;
    if let Some(key) = find_sensitive_json_key(&v) {
        return Err(format!("sensitive_key_leaked({key})"));
    }
    Ok(v)
}

fn non_empty_str_field(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    obj.get(key)
        .and_then(|x| x.as_str())
        .is_some_and(|s| !s.trim().is_empty())
}

fn run_sdk_smoke() -> Result<u8, String> {
    use chrono::Datelike;
    use thukit::sdk_api::{
        AcademicStageDto, AccountStateDto, BankLedgerDto, ClientHandle, LoginStageDto,
        ReadPolicyDto,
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
    )
    .map_err(|e| format!("sdk_smoke_init_failed: {e}"))?;

    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "executor_unavailable")?;

    let mut failures: Vec<String> = Vec::new();
    let mut passed = 0usize;

    executor.block_on(async {
        let mut check = |name: &str, res: Result<String, String>| match res {
            Ok(detail) => {
                passed += 1;
                println!("  [PASS] ClientHandle::{name} ({detail})");
            }
            Err(err) => {
                println!("  [FAIL] ClientHandle::{name} -> {err}");
                failures.push(format!("{name}: {err}"));
            }
        };

        let mut status = handle.auth_status();
        if status.identity.state == AccountStateDto::RestoredUnverified {
            if let Ok(revalidated) = handle.identity_revalidate_restored_session().await {
                status = revalidated;
            }
        }
        if status.identity.state != AccountStateDto::Authenticated {
            if let (Some(u), Some(p)) = (username, password) {
                match handle
                    .login_identity(u, p, LoginStageDto::Auto, true, false)
                    .await
                {
                    Ok(_) => {
                        status = handle.auth_status();
                    }
                    Err(err) => {
                        check("login_identity", Err(err.to_string()));
                    }
                }
            }
        }

        check(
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
        check("overview_day", ov_res);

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
                    Ok(format!("courses={}", res.data.courses.len()))
                }
            });
        check("learn_courses", courses_res);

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
            check("learn_homework_grades", hw_grades_res);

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
            check("learn_announcements", ann_res);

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
                    Ok(format!("items={}", res.data.items.len()))
                });
            check("learn_homework", hw_list_res);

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
            check("learn_files", files_res);
        } else {
            check("learn_homework_grades", Err("missing_course_ref".into()));
            check("learn_announcements", Err("missing_course_ref".into()));
            check("learn_homework", Err("missing_course_ref".into()));
            check("learn_files", Err("missing_course_ref".into()));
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
        check("registrar_grades", grades_res);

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
        check("registrar_semester_schedule", sched_res);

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
        check("registrar_exams", exams_res);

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
        check("program_completion_result", prog_res);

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
        check("course_selection_selected_courses_json", cs_selected_res);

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
        check("info_all_completed_grades_json", all_grades_res);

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
        check("info_student_status_info_json", status_info_res);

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
        check("info_user_profile_json", prof_res);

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
        check("info_workbench_summary_json", wb_res);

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
        check("info_workbench_apps_json", wb_apps_res);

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
        check("info_events_month_calendar_json", ev_cal_res);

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
        check("info_service_hall_count_json", hall_cnt_res);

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
        check("info_service_hall_list_json", hall_list_res);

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
        check("info_department_directory_json", dept_dir_res);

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
        check("campus_headlines_json", headlines_res);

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
        check("info_official_school_calendar_json", school_cal_res);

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
        check("info_unified_search_counts_json", search_cnt_res);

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
                    Ok(format!("libraries={}", res.data.libraries.len()))
                }
            });
        check("library_directory", lib_dir_res);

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
                    Ok(format!("floors={}", res.data.items.len()))
                });
            check("library_floors", lib_floors_res);
        } else {
            check("library_floors", Err("missing_library_ref".into()));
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
        check("library_traffic_snapshot_json", lib_traffic_res);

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
                Ok(format!("buildings={}", res.data.items.len()))
            });
        check("classroom_buildings", classroom_res);

        let lib_room_cat_res = handle
            .library_room_catalog_result()
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| {
                let d = &res.data;
                if d.kinds.is_empty() || d.room_count == 0 {
                    return Err("library_room_catalog_empty".into());
                }
                Ok(format!("kinds={}, rooms={}", d.kinds.len(), d.room_count))
            });
        check("library_room_catalog_result", lib_room_cat_res);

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
                Ok(format!("scenes={}", arr.len()))
            });
        check("teaching_study_room_scenes_json", study_scenes_res);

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
        check("sports_resources_result", sports_res);

        let sports_hist_res = handle
            .sports_venue_history_records_json(year_str, year_start, today.clone(), 1, 10)
            .await
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                let v = parse_safe_json(&raw)?;
                let arr = v.as_array().ok_or("expected_json_array")?;
                Ok(format!("records={}", arr.len()))
            });
        check("sports_venue_history_records_json", sports_hist_res);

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
        check("campus_card_account", card_res);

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
        check("electricity_remainder", elec_res);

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
        check("bank_finance_comprehensive_summary_json", fin_res);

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
        check("bank_payment_ledger_result", ledger_res);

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
        check("invoice_list_detailed_json", inv_detailed_res);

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
        check("cloud_server_info_json", cloud_res);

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
                Ok(format!("repos={}", arr.len()))
            });
        check("cloud_repos_json", cloud_repos_res);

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
        check("mail_folders_json", mail_folders_res);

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
        check("campus_bus_live_or_fallback_json", bus_res);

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
                Ok(format!("units={}", arr.len()))
            });
        check("phonebook_top_units_json", phonebook_res);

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
        check("ecollection_database_types_json", ecoll_res);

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
                Ok(format!("events={}", arr.len()))
            });
        check("hall_recent_events_json", hall_ev_res);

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
                Ok(format!("jobs={}", arr.len()))
            });
        check("career_job_posts_json", career_res);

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
        check("discover_lib_scopes_json", discover_res);
    });

    println!(
        "\nClientHandle 冒烟结束：{passed} 通过，{} 失败。",
        failures.len()
    );
    Ok(if failures.is_empty() { 0 } else { 1 })
}
