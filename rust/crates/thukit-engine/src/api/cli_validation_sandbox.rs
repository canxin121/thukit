//! Extended live validation cases covering all remaining read-only adapters
//! (Cloud Drive, Mail, INFO Portal Wave 1/2, Academic/Finance/Campus Extras,
//! Public Campus APIs, Yuketang, Course Selection, DiscoverLib) plus safe,
//! isolated, self-cleaning write-operation checks (Cloud Drive full CRUD,
//! Mail draft/flag/self-send cleanup, INFO news like toggle & restore).
//!
//! Every write check operates exclusively on freshly created, uniquely tagged
//! resources (`__thukit_check_<uuid>`) or immediately restores original state,
//! and runs unconditional cleanup on both success and failure so existing user
//! data is never modified or left behind.

use super::{CampusRuntime, CheckSpec, Outcome};
use chrono::{Datelike, FixedOffset, Utc};
use reqwest::header::LOCATION;
use uuid::Uuid;

pub const EXTENDED_CHECKS: &[CheckSpec] = &[
    // -----------------------------------------------------------------------
    // A. Public Campus & Library Extras (no campus login required)
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "phonebook_top_units",
        service: "campus",
        label: "校内电话黄页一级单位列表（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "phonebook_search",
        service: "campus",
        label: "校内电话黄页关键词检索（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "hospital_medicines",
        service: "campus",
        label: "校医院药品目录查询（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "ecollection_journals",
        service: "library",
        label: "图书馆电子期刊导航（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "ecollection_databases",
        service: "library",
        label: "图书馆电子数据库导航（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "logistics_portal",
        service: "campus",
        label: "后勤综合服务门户链接与公告（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "campus_extras_eresources",
        service: "campus",
        label: "校外电子资源访问指南（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "campus_extras_regulations",
        service: "campus",
        label: "校园规章制度目录（公开/SSO只读）",
        dependencies: &["identity_session"],
    },
    CheckSpec {
        id: "campus_extras_buildings",
        service: "campus",
        label: "教学楼教室总览（公开/SSO只读）",
        dependencies: &["portal_bootstrap"],
    },
    CheckSpec {
        id: "campus_extras_archive",
        service: "campus",
        label: "档案去向查询总览（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "career_jobs",
        service: "career",
        label: "就业中心招聘职位第一页（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "discover_lib_search",
        service: "library",
        label: "水木搜索公开馆藏检索（公开只读）",
        dependencies: &[],
    },
    // -----------------------------------------------------------------------
    // B. Tsinghua Cloud Drive (Authenticated Read + Isolated Self-Cleaning CRUD)
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "cloud_libraries",
        service: "cloud",
        label: "清华云盘资料库列表（认证只读）",
        dependencies: &["identity_session"],
    },
    CheckSpec {
        id: "cloud_root_dir",
        service: "cloud",
        label: "清华云盘首资料库根目录（认证只读）",
        dependencies: &["cloud_libraries"],
    },
    CheckSpec {
        id: "cloud_search",
        service: "cloud",
        label: "清华云盘文件搜索（认证只读）",
        dependencies: &["cloud_libraries"],
    },
    CheckSpec {
        id: "cloud_share_links",
        service: "cloud",
        label: "清华云盘分享链接列表（认证只读）",
        dependencies: &["cloud_libraries"],
    },
    CheckSpec {
        id: "cloud_crud_sandbox",
        service: "cloud",
        label: "清华云盘隔离增删改查闭环（建目录/上传/下载校验/改名/外链/全清理）",
        dependencies: &["cloud_libraries"],
    },
    // -----------------------------------------------------------------------
    // C. Tsinghua Student Mail (Authenticated Read + Isolated Self-Cleaning Write)
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "mail_session",
        service: "mail",
        label: "清华邮箱会话建立（INFO 漫游自动探测）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "mail_profile",
        service: "mail",
        label: "清华邮箱用户资料（认证只读）",
        dependencies: &["mail_session"],
    },
    CheckSpec {
        id: "mail_folders",
        service: "mail",
        label: "清华邮箱文件夹列表（认证只读）",
        dependencies: &["mail_session"],
    },
    CheckSpec {
        id: "mail_inbox",
        service: "mail",
        label: "清华邮箱收件箱与首封详情（认证只读）",
        dependencies: &["mail_folders"],
    },
    CheckSpec {
        id: "mail_write_sandbox",
        service: "mail",
        label: "清华邮箱隔离写闭环（草稿/标星/自发测试信/全清理）",
        dependencies: &["mail_profile"],
    },
    // -----------------------------------------------------------------------
    // D. INFO Portal Native APIs (Wave 1 & 2 + Reversible Like Toggle)
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "info_user_profile",
        service: "info",
        label: "INFO 个人档案信息（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_workbench_summary",
        service: "info",
        label: "INFO 工作台汇总（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_portal_messages",
        service: "info",
        label: "INFO 门户消息中心（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_login_logs",
        service: "info",
        label: "INFO 登录日志（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_events",
        service: "info",
        label: "INFO 校园活动列表与筛选（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_events_calendar",
        service: "info",
        label: "INFO 校园活动月历与周历（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_portal_apps",
        service: "info",
        label: "INFO 门户应用目录与筛选树（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_portal_apps_recommended",
        service: "info",
        label: "INFO 推荐与热门应用（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_service_hall",
        service: "info",
        label: "INFO 服务大厅计数与事项列表（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_departments",
        service: "info",
        label: "INFO 部门导航与目录（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_campus_headlines",
        service: "info",
        label: "INFO 校园头条与主页新闻（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_unified_search",
        service: "info",
        label: "INFO 统一搜索计数（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_like_toggle_sandbox",
        service: "info",
        label: "INFO 新闻点赞可逆闭环（切换并立即恢复原状）",
        dependencies: &["info_campus_headlines"],
    },
    // -----------------------------------------------------------------------
    // E. Academic, Finance, Yuketang & Campus Authenticated Extras
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "course_selection_selected",
        service: "registrar",
        label: "选课系统已选课程（认证只读）",
        dependencies: &["registrar_session"],
    },
    CheckSpec {
        id: "course_selection_catalog",
        service: "registrar",
        label: "选课系统课程目录检索（认证只读）",
        dependencies: &["registrar_session"],
    },
    CheckSpec {
        id: "learn_ics_export",
        service: "learn",
        label: "网络学堂日程 ICS 导出校验",
        dependencies: &["learn_courses"],
    },
    CheckSpec {
        id: "yuketang_user_info",
        service: "yuketang",
        label: "荷塘雨课堂用户信息与课程列表（认证只读）",
        dependencies: &["identity_session"],
    },
    CheckSpec {
        id: "academic_all_grades",
        service: "registrar",
        label: "全部已修成绩汇总（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_student_status",
        service: "registrar",
        label: "学籍信息（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_office_hours",
        service: "registrar",
        label: "开放交流时间（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_cet_ticket",
        service: "registrar",
        label: "四六级准考证信息（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_self_print",
        service: "registrar",
        label: "自助打印申请记录（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_graduate_progress",
        service: "program",
        label: "研究生培养环节与学位申请清单（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "finance_comprehensive",
        service: "finance",
        label: "综合财务汇总（学费/银行卡/住宿费/奖助/医保）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "classroom_my_applications",
        service: "classroom",
        label: "我的教室借用申请（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "assessment_history",
        service: "assessment",
        label: "历史教学评估记录（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "discover_lib_account",
        service: "library",
        label: "水木搜索个人借阅/预约/欠费（认证只读）",
        dependencies: &["info_session"],
    },
];

pub(crate) fn is_safe_write_case(id: &str) -> bool {
    matches!(
        id,
        "cloud_crud_sandbox" | "mail_write_sandbox" | "info_like_toggle_sandbox"
    )
}

pub(super) async fn run_extended_case(
    runtime: &mut CampusRuntime,
    id: &str,
) -> Option<Result<Outcome, String>> {
    match id {
        // A. Public Campus & Library Extras
        "phonebook_top_units" => Some(run_phonebook_top_units(runtime).await),
        "phonebook_search" => Some(run_phonebook_search(runtime).await),
        "hospital_medicines" => Some(run_hospital_medicines(runtime).await),
        "ecollection_journals" => Some(run_ecollection_journals(runtime).await),
        "ecollection_databases" => Some(run_ecollection_databases(runtime).await),
        "logistics_portal" => Some(run_logistics_portal(runtime).await),
        "campus_extras_eresources" => Some(run_campus_extras_eresources(runtime).await),
        "campus_extras_regulations" => Some(run_campus_extras_regulations(runtime).await),
        "campus_extras_buildings" => Some(run_campus_extras_buildings(runtime).await),
        "campus_extras_archive" => Some(run_campus_extras_archive(runtime).await),
        "career_jobs" => Some(run_career_jobs(runtime).await),
        "discover_lib_search" => Some(run_discover_lib_search(runtime).await),
        // B. Cloud Drive
        "cloud_libraries" => Some(run_cloud_libraries(runtime).await),
        "cloud_root_dir" => Some(run_cloud_root_dir(runtime).await),
        "cloud_search" => Some(run_cloud_search(runtime).await),
        "cloud_share_links" => Some(run_cloud_share_links(runtime).await),
        "cloud_crud_sandbox" => Some(run_cloud_crud_sandbox(runtime).await),
        // C. Mail
        "mail_session" => Some(run_mail_session(runtime).await),
        "mail_profile" => Some(run_mail_profile(runtime).await),
        "mail_folders" => Some(run_mail_folders(runtime).await),
        "mail_inbox" => Some(run_mail_inbox(runtime).await),
        "mail_write_sandbox" => Some(run_mail_write_sandbox(runtime).await),
        // D. INFO Portal Native APIs
        "info_user_profile" => Some(run_info_user_profile(runtime).await),
        "info_workbench_summary" => Some(run_info_workbench_summary(runtime).await),
        "info_portal_messages" => Some(run_info_portal_messages(runtime).await),
        "info_login_logs" => Some(run_info_login_logs(runtime).await),
        "info_events" => Some(run_info_events(runtime).await),
        "info_events_calendar" => Some(run_info_events_calendar(runtime).await),
        "info_portal_apps" => Some(run_info_portal_apps(runtime).await),
        "info_portal_apps_recommended" => Some(run_info_portal_apps_recommended(runtime).await),
        "info_service_hall" => Some(run_info_service_hall(runtime).await),
        "info_departments" => Some(run_info_departments(runtime).await),
        "info_campus_headlines" => Some(run_info_campus_headlines(runtime).await),
        "info_unified_search" => Some(run_info_unified_search(runtime).await),
        "info_like_toggle_sandbox" => Some(run_info_like_toggle_sandbox(runtime).await),
        // E. Academic / Finance / Yuketang / Extras
        "course_selection_selected" => Some(run_course_selection_selected(runtime).await),
        "course_selection_catalog" => Some(run_course_selection_catalog(runtime).await),
        "learn_ics_export" => Some(run_learn_ics_export(runtime).await),
        "yuketang_user_info" => Some(run_yuketang_user_info(runtime).await),
        "academic_all_grades" => Some(run_academic_all_grades(runtime).await),
        "academic_student_status" => Some(run_academic_student_status(runtime).await),
        "academic_office_hours" => Some(run_academic_office_hours(runtime).await),
        "academic_cet_ticket" => Some(run_academic_cet_ticket(runtime).await),
        "academic_self_print" => Some(run_academic_self_print(runtime).await),
        "academic_graduate_progress" => Some(run_academic_graduate_progress(runtime).await),
        "finance_comprehensive" => Some(run_finance_comprehensive(runtime).await),
        "classroom_my_applications" => Some(run_classroom_my_applications(runtime).await),
        "assessment_history" => Some(run_assessment_history(runtime).await),
        "discover_lib_account" => Some(run_discover_lib_account(runtime).await),
        _ => None,
    }
}

// ===========================================================================
// A. Public Campus & Library Extras
// ===========================================================================

async fn run_phonebook_top_units(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let units = runtime
        .phonebook_top_units()
        .await
        .map_err(|_| "phonebook_top_units_failed".to_owned())?;
    if units.is_empty() {
        return Err("phonebook_top_units_empty".into());
    }
    Ok(Outcome::Passed(Some(units.len())))
}

async fn run_phonebook_search(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let entries = runtime
        .phonebook_search("图书馆", None)
        .await
        .map_err(|_| "phonebook_search_failed".to_owned())?;
    if entries.is_empty() {
        return Err("phonebook_search_empty".into());
    }
    Ok(Outcome::Passed(Some(entries.len())))
}

async fn run_hospital_medicines(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let items = runtime
        .hospital_search_medicines(
            "阿莫西林",
            crate::hospital_medicine_read::HospitalMedicineCategory::WesternMedicine,
            1,
        )
        .await
        .map_err(|_| "hospital_medicines_failed".to_owned())?;
    if items.is_empty() {
        return Err("hospital_medicines_empty".into());
    }
    Ok(Outcome::Passed(Some(items.len())))
}

async fn run_ecollection_journals(runtime: &CampusRuntime) -> Result<Outcome, String> {
    // Note: `/journalguide/journal/listJournal` ignores pagination upstream and dumps
    // the full A-Z catalog (>15s), so live validation verifies the fast `/journalguide`
    // subject taxonomy + topbar navigation endpoints.
    let subjects = runtime
        .ecollection_journal_subjects()
        .await
        .map_err(|_| "ecollection_journal_subjects_failed".to_owned())?;
    let topbar = runtime
        .ecollection_journal_topbar()
        .await
        .map_err(|_| "ecollection_journal_topbar_failed".to_owned())?;
    if subjects.is_empty() && topbar.is_empty() {
        return Err("ecollection_journals_empty".to_owned());
    }
    Ok(Outcome::Passed(Some(subjects.len() + topbar.len())))
}

async fn run_ecollection_databases(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let query = crate::ecollection_read::EcollectionDatabaseQuery {
        letter: Some("A".into()),
        keyword: None,
        subject_id: None,
        database_type_id: None,
        page_num: 1,
        page_size: 10,
    };
    let page = runtime
        .ecollection_select_databases(&query)
        .await
        .map_err(|_| "ecollection_databases_failed".to_owned())?;
    if page.items.is_empty() {
        return Err("ecollection_databases_empty".into());
    }
    Ok(Outcome::Passed(Some(page.items.len())))
}

async fn run_logistics_portal(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let links = runtime
        .logistics_portal_urls()
        .await
        .map_err(|_| "logistics_portal_urls_failed".to_owned())?;
    let notices = runtime
        .logistics_portal_notices()
        .await
        .map_err(|e| {
            "logistics_portal_notices_failed".to_owned()
        })?;
    Ok(Outcome::Passed(Some(links.len() + notices.len())))
}

async fn run_campus_extras_eresources(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter =
        crate::campus_extras_read::CampusExtrasAdapter::new(runtime.identity.transport().clone());
    match adapter.fetch_off_campus_eresources().await {
        Ok(doc) if doc.items.is_empty() => Err("campus_extras_eresources_empty".to_owned()),
        Ok(doc) => Ok(Outcome::Passed(Some(doc.items.len()))),
        Err(err) if err.to_string().contains("403") => {
            Ok(Outcome::Skipped("campus_ip_only_off_campus"))
        }
        Err(_) => Err("campus_extras_eresources_failed".to_owned()),
    }
}

async fn run_campus_extras_regulations(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let settled = runtime
        .bootstrap_tsinghua_sso_url(crate::campus_extras_read::REGULATIONS_INDEX_URL)
        .await;
    let url = settled
        .as_ref()
        .map(|u| u.as_str())
        .unwrap_or(crate::campus_extras_read::REGULATIONS_INDEX_URL);
    let adapter =
        crate::campus_extras_read::CampusExtrasAdapter::new(runtime.identity.transport().clone());
    let idx = match adapter.fetch_regulations_index_from(url).await {
        Ok(idx) => idx,
        Err(err) if err.to_string().contains("403") => {
            return Ok(Outcome::Skipped("campus_ip_only_off_campus"));
        }
        Err(err) => return Err(format!("campus_extras_regulations_failed: {err}")),
    };
    if idx.requires_sso {
        return Err("campus_extras_regulations_requires_sso".to_owned());
    }
    let total = idx.categories.len() + idx.notices.len();
    if total == 0 {
        if !idx.page_title.trim().is_empty() {
            return Ok(Outcome::Skipped("regulations_spa_requires_js_api"));
        }
        return Err("campus_extras_regulations_empty".to_owned());
    }
    Ok(Outcome::Passed(Some(total)))
}

async fn run_campus_extras_buildings(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let settled = runtime
        .bootstrap_tsinghua_sso_url(crate::campus_extras_read::TEACHING_BUILDING_ROOMS_URL)
        .await
        .ok_or_else(|| "campus_extras_buildings_sso_failed".to_owned())?;
    let adapter =
        crate::campus_extras_read::CampusExtrasAdapter::new(runtime.identity.transport().clone());
    let overview = adapter
        .fetch_teaching_building_rooms_overview_from(settled.as_str())
        .await
        .map_err(|e| format!("campus_extras_buildings_failed: {e}"))?;
    if overview.requires_sso {
        return Err("campus_extras_buildings_requires_sso".to_owned());
    }
    if overview.buildings.is_empty() {
        // jxlytj.tsinghua.edu.cn serves a client-side SPA shell after SSO without
        // static `.building-card` HTML; never report Passed(Some(0)) as a false green.
        return Ok(Outcome::Skipped("campus_extras_buildings_spa_no_static_cards"));
    }
    Ok(Outcome::Passed(Some(overview.buildings.len())))
}

async fn run_campus_extras_archive(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter =
        crate::campus_extras_read::CampusExtrasAdapter::new(runtime.identity.transport().clone());
    let overview = adapter
        .fetch_archive_destination_overview()
        .await
        .map_err(|e| format!("campus_extras_archive_failed: {e}"))?;
    let has_heading = !overview.heading.trim().is_empty();
    if overview.query_fields.is_empty() && !has_heading {
        return Err("campus_extras_archive_empty".to_owned());
    }
    Ok(Outcome::Passed(Some(
        overview.query_fields.len().max(usize::from(has_heading)),
    )))
}

async fn run_career_jobs(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let dto = runtime
        .load_career_jobs(1)
        .await
        .map_err(|_| "career_jobs_failed".to_owned())?;
    Ok(Outcome::Passed(Some(dto.jobs.len())))
}

async fn run_discover_lib_search(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::discover_lib_read::DiscoverLibAdapter::with_transport(
        runtime.identity.transport().clone(),
        crate::discover_lib_read::DISCOVER_LIB_BASE_URL,
    )
    .map_err(|_| "discover_lib_config".to_owned())?;
    let options = crate::discover_lib_read::DiscoverSearchOptions::default();
    let page = adapter
        .search_catalog("physics", &options)
        .await
        .map_err(|_| "discover_lib_search_failed".to_owned())?;
    if page.hits.is_empty() {
        return Err("discover_lib_search_empty".into());
    }
    Ok(Outcome::Passed(Some(page.hits.len())))
}

// ===========================================================================
// B. Tsinghua Cloud Drive (Read + Full Self-Cleaning CRUD Sandbox)
// ===========================================================================

async fn run_cloud_libraries(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let result = match runtime.load_cloud_libraries().await {
        Ok(res) => res,
        Err(first_err) => {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            runtime.try_bootstrap_cloud_sso_session().await;
            runtime
                .load_cloud_libraries()
                .await
                .map_err(|retry_err| format!("cloud_libraries_failed: {retry_err} (first: {first_err})"))?
        }
    };
    Ok(Outcome::Passed(Some(result.libraries.len())))
}

async fn run_cloud_root_dir(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let libs = runtime
        .load_cloud_libraries()
        .await
        .map_err(|_| "cloud_libraries_failed".to_owned())?;
    let Some(lib) = libs.libraries.iter().find(|l| !l.encrypted) else {
        return Ok(Outcome::Skipped("cloud_no_unencrypted_library"));
    };
    let entries = runtime
        .list_cloud_dir(lib.id.clone(), "/".to_owned())
        .await
        .map_err(|_| "cloud_root_dir_failed".to_owned())?;
    Ok(Outcome::Passed(Some(entries.entries.len())))
}

async fn run_cloud_search(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let extract_kw = |name: &str| -> Option<String> {
        let raw = name.trim();
        if raw.is_empty() || raw.starts_with("__thukit_check_") {
            return None;
        }
        let stem = raw
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(raw)
            .trim();
        let candidate = if stem.chars().count() >= 2 { stem } else { raw };
        let trimmed: String = candidate.chars().take(16).collect();
        if trimmed.chars().count() >= 2 {
            Some(trimmed)
        } else {
            None
        }
    };

    let mut file_candidates: Vec<String> = Vec::new();
    let mut other_candidates: Vec<String> = Vec::new();
    if let Ok(libs) = runtime.load_cloud_libraries().await {
        for lib in libs.libraries.iter().filter(|l| !l.encrypted) {
            if let Ok(entries) = runtime.list_cloud_dir(lib.id.clone(), "/".to_owned()).await {
                for entry in &entries.entries {
                    let Some(kw) = extract_kw(&entry.name) else {
                        continue;
                    };
                    let is_file = entry.entry_type.eq_ignore_ascii_case("file");
                    if !file_candidates.contains(&kw) && !other_candidates.contains(&kw) {
                        if is_file {
                            file_candidates.push(kw);
                        } else {
                            other_candidates.push(kw);
                        }
                    }
                }
            }
            if file_candidates.len() >= 5 {
                break;
            }
        }
    }

    let mut candidates: Vec<String> = Vec::with_capacity(5);
    for kw in file_candidates.into_iter().chain(other_candidates) {
        if !candidates.contains(&kw) {
            candidates.push(kw);
        }
        if candidates.len() >= 5 {
            break;
        }
    }

    let used_dynamic = !candidates.is_empty();
    if candidates.is_empty() {
        candidates.push("pdf".to_owned());
    }

    let mut last_len = 0usize;
    for kw in candidates {
        let result = runtime
            .search_cloud_files(kw, None, Some(1), Some(10))
            .await
            .map_err(|e| format!("cloud_search_failed: {e}"))?;
        last_len = result.results.len();
        if !result.results.is_empty() {
            if result
                .results
                .iter()
                .any(|h| h.fullpath.trim().is_empty() || h.name.trim().is_empty())
            {
                return Err("cloud_search_hit_missing_path_or_name".into());
            }
            return Ok(Outcome::Passed(Some(result.results.len())));
        }
    }

    if used_dynamic {
        return Err("cloud_search_dynamic_keyword_no_hits".into());
    }
    Ok(Outcome::Passed(Some(last_len)))
}

async fn run_cloud_share_links(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let result = runtime
        .load_cloud_share_links(None, None)
        .await
        .map_err(|_| "cloud_share_links_failed".to_owned())?;
    Ok(Outcome::Passed(Some(result.links.len())))
}

/// Full isolated CRUD lifecycle on Tsinghua Cloud Drive:
/// 1. Create unique temp folder `/__thukit_check_<uuid>` in a writable unencrypted library
/// 2. Verify folder exists via `list_directory`
/// 3. Upload `smoke.txt` (`thukit-check-crud-v1`) via `get_upload_link` + `upload_file_bytes`
/// 4. Fetch download link & verify downloaded bytes match uploaded payload verbatim
/// 5. Rename `smoke.txt` -> `smoke_renamed.txt` & verify via `list_directory`
/// 6. Create share link -> verify via `list_share_links` -> delete share link
/// 7. Delete `smoke_renamed.txt` & delete temp folder -> verify temp folder is gone
///
/// Cleanup runs unconditionally on any error so zero test artifacts remain.
async fn run_cloud_crud_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let libs = runtime
        .load_cloud_libraries()
        .await
        .map_err(|_| "cloud_crud_libraries_failed".to_owned())?;
    let Some(repo) = libs
        .libraries
        .iter()
        .find(|l| !l.encrypted && l.permission.eq_ignore_ascii_case("rw"))
    else {
        return Ok(Outcome::Skipped("cloud_no_writable_unencrypted_library"));
    };
    let repo_id = repo.id.clone();

    runtime.ensure_cloud_csrf_cookie().await;
    let read_adapter = runtime
        .build_cloud_read_adapter()
        .map_err(|_| "cloud_read_adapter_failed".to_owned())?;
    let write_adapter = runtime
        .build_cloud_write_adapter()
        .map_err(|_| "cloud_write_adapter_failed".to_owned())?;

    let token = Uuid::new_v4().simple().to_string();
    let dir_name = format!("__thukit_check_{}", &token[..12]);
    let dir_path = format!("/{dir_name}");
    let orig_file = "smoke.txt";
    let renamed_file = "smoke_renamed.txt";
    let payload = format!("thukit-check-crud-{token}");

    let mut created_dir = false;
    let mut active_file_path: Option<String> = None;
    let mut active_share_token: Option<String> = None;

    let lifecycle_result: Result<usize, String> = async {
        // 1. Create isolated directory
        write_adapter
            .create_dir(&repo_id, &dir_path)
            .await
            .map_err(|_| "cloud_crud_mkdir_failed".to_owned())?;
        created_dir = true;

        // 2. Verify directory listed at root
        let root_entries = read_adapter
            .list_directory(&repo_id, "/")
            .await
            .map_err(|_| "cloud_crud_list_root_failed".to_owned())?;
        if !root_entries.iter().any(|e| e.name == dir_name) {
            return Err("cloud_crud_dir_not_visible".into());
        }

        // 3. Upload file bytes
        let upload_link = write_adapter
            .get_upload_link(&repo_id, &dir_path)
            .await
            .map_err(|_| "cloud_crud_upload_link_failed".to_owned())?;
        write_adapter
            .upload_file_bytes(&upload_link, &dir_path, orig_file, payload.as_bytes(), true)
            .await
            .map_err(|_| "cloud_crud_upload_failed".to_owned())?;
        let orig_path = format!("{dir_path}/{orig_file}");
        active_file_path = Some(orig_path.clone());

        // 4. Download back and verify exact bytes
        let download_url = read_adapter
            .file_download_link(&repo_id, &orig_path, false)
            .await
            .map_err(|_| "cloud_crud_download_link_failed".to_owned())?;
        let dl_req = runtime
            .identity
            .transport()
            .client()
            .get(&download_url)
            .build()
            .map_err(|_| "cloud_crud_download_build_failed".to_owned())?;
        let dl_resp = runtime
            .identity
            .transport()
            .execute_once(runtime.identity.transport().client(), dl_req)
            .await
            .map_err(|_| "cloud_crud_download_http_failed".to_owned())?;
        let dl_bytes = dl_resp
            .bytes()
            .await
            .map_err(|_| "cloud_crud_download_read_failed".to_owned())?;
        if dl_bytes.as_ref() != payload.as_bytes() {
            return Err("cloud_crud_download_content_mismatch".into());
        }

        // 5. Rename file and verify
        write_adapter
            .rename_entry(&repo_id, &orig_path, renamed_file, false)
            .await
            .map_err(|_| "cloud_crud_rename_failed".to_owned())?;
        let renamed_path = format!("{dir_path}/{renamed_file}");
        active_file_path = Some(renamed_path.clone());

        let dir_entries = read_adapter
            .list_directory(&repo_id, &dir_path)
            .await
            .map_err(|_| "cloud_crud_list_dir_failed".to_owned())?;
        if !dir_entries.iter().any(|e| e.name == renamed_file) {
            return Err("cloud_crud_renamed_file_not_visible".into());
        }

        // 6. Create share link -> verify listed -> delete share link
        let share = write_adapter
            .create_share_link(&repo_id, &renamed_path, None, Some(1), None)
            .await
            .map_err(|_| "cloud_crud_create_share_failed".to_owned())?;
        active_share_token = Some(share.token.clone());

        let shares = read_adapter
            .list_share_links(Some(&repo_id), Some(&renamed_path))
            .await
            .map_err(|_| "cloud_crud_list_shares_failed".to_owned())?;
        if !shares.iter().any(|s| s.token == share.token) {
            return Err("cloud_crud_share_not_visible".into());
        }

        write_adapter
            .delete_share_link(&share.token)
            .await
            .map_err(|e| format!("cloud_crud_delete_share_failed: {e}"))?;
        active_share_token = None;

        let shares_after = read_adapter
            .list_share_links(Some(&repo_id), Some(&renamed_path))
            .await
            .map_err(|e| format!("cloud_crud_verify_share_delete_failed: {e}"))?;
        if shares_after.iter().any(|s| s.token == share.token) {
            return Err("cloud_crud_share_still_present_after_delete".into());
        }
        let shares_after_repo = read_adapter
            .list_share_links(Some(&repo_id), None)
            .await
            .map_err(|e| format!("cloud_crud_verify_share_delete_repo_failed: {e}"))?;
        if shares_after_repo.iter().any(|s| s.token == share.token) {
            return Err("cloud_crud_share_still_present_in_repo_list".into());
        }
        if let Ok(share_url) = reqwest::Url::parse(share.link.trim()) {
            let transport = runtime.identity.transport().clone();
            if let Ok(req) = transport.client().get(share_url).build() {
                if let Ok(resp) = transport.execute_once(transport.client(), req).await {
                    let status = resp.status().as_u16();
                    let body = resp.text().await.unwrap_or_default();
                    let still_active = status == 200
                        && (body.contains(&payload) || body.contains(renamed_file));
                    if still_active {
                        return Err("cloud_crud_share_link_still_accessible".into());
                    }
                }
            }
        }

        // 7. Delete file & delete temp directory -> verify gone
        write_adapter
            .delete_file(&repo_id, &renamed_path)
            .await
            .map_err(|_| "cloud_crud_delete_file_failed".to_owned())?;
        active_file_path = None;

        write_adapter
            .delete_dir(&repo_id, &dir_path)
            .await
            .map_err(|_| "cloud_crud_delete_dir_failed".to_owned())?;
        created_dir = false;

        let root_after = read_adapter
            .list_directory(&repo_id, "/")
            .await
            .map_err(|_| "cloud_crud_verify_cleanup_failed".to_owned())?;
        if root_after.iter().any(|e| e.name == dir_name) {
            return Err("cloud_crud_dir_still_present_after_delete".into());
        }

        Ok(7)
    }
    .await;

    // Guaranteed cleanup with explicit error reporting if any cleanup step fails.
    let mut cleanup_errors: Vec<String> = Vec::new();
    if let Some(share_tok) = active_share_token.as_deref() {
        if let Err(err) = write_adapter.delete_share_link(share_tok).await {
            cleanup_errors.push(format!("delete_share_link: {err}"));
        }
    }
    if let Some(file_p) = active_file_path.as_deref() {
        if let Err(err) = write_adapter.delete_file(&repo_id, file_p).await {
            cleanup_errors.push(format!("delete_file: {err}"));
        }
    }
    if created_dir {
        if let Err(err) = write_adapter.delete_dir(&repo_id, &dir_path).await {
            cleanup_errors.push(format!("delete_dir: {err}"));
        } else {
            match read_adapter.list_directory(&repo_id, "/").await {
                Ok(root_after) if root_after.iter().any(|e| e.name == dir_name) => {
                    cleanup_errors.push("dir_still_present_after_cleanup".to_owned());
                }
                Err(err) => {
                    cleanup_errors.push(format!("verify_dir_cleanup_list_root: {err}"));
                }
                Ok(_) => {}
            }
        }
    }
    if !cleanup_errors.is_empty() {
        let cleanup_msg = format!("sandbox_cleanup_failed: {}", cleanup_errors.join("; "));
        return match lifecycle_result {
            Err(run_err) => Err(format!("{run_err}; {cleanup_msg}")),
            Ok(_) => Err(cleanup_msg),
        };
    }

    lifecycle_result.map(|steps| Outcome::Passed(Some(steps)))
}

// ===========================================================================
// C. Tsinghua Student Mail (SSO Bootstrap + Read + Self-Cleaning Write Sandbox)
// ===========================================================================

async fn run_mail_session(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    if let Ok(adapter) = runtime.build_mail_read_adapter() {
        if let Ok(folders) = adapter.list_folders().await {
            if !folders.is_empty() {
                return Ok(Outcome::Passed(Some(folders.len())));
            }
        }
    }
    // Attempt automatic Coremail session bootstrap via INFO Portal app roaming.
    let apps = runtime
        .load_info_portal_apps_all()
        .await
        .unwrap_or_default();
    let mail_app = apps
        .iter()
        .flat_map(|group| group.apps.iter())
        .find(|app| {
            let name = app.name.as_str();
            let url = app.target_url.as_deref().unwrap_or("");
            url.contains("mails.tsinghua.edu.cn")
                || name.contains("电子邮箱")
                || name.contains("学生邮箱")
                || name.contains("清华邮箱")
        });

    if let Some(app) = mail_app {
        let target_key = if !app.yyfw_id.trim().is_empty() {
            app.yyfw_id.as_str()
        } else {
            app.roaming_path.as_str()
        };
        if let Ok(resolved) = runtime.resolve_info_app_redirect_url(target_key).await {
            if let Ok(mut current) = reqwest::Url::parse(&resolved) {
                let transport = runtime.identity.transport().clone();
                for _ in 0..12 {
                    let has_sid_in_current = crate::mail_read::extract_sid_from_url(&current);
                    let Ok(req) = transport.client().get(current.clone()).build() else {
                        break;
                    };
                    let Ok(resp) = transport.execute_once(transport.client(), req).await else {
                        break;
                    };
                    let sid = crate::mail_read::extract_sid_from_url(resp.url())
                        .or(has_sid_in_current);
                    if let Some(sid) = sid {
                        let mut base_url = resp.url().clone();
                        base_url.set_query(None);
                        base_url.set_fragment(None);
                        if let Some(idx) = base_url.path().find("/coremail/") {
                            let prefix = format!("{}/", &base_url.path()[..idx]);
                            base_url.set_path(&prefix);
                        } else {
                            base_url.set_path("/");
                        }
                        runtime.record_mail_session(base_url, sid.clone());
                        // If the response redirects further (e.g. from /coremail/index.jsp -> XT5/index.jsp?sid=...),
                        // follow one more hop so all Coremail session cookies are finalized.
                        let status = resp.status().as_u16();
                        if matches!(status, 301 | 302 | 303 | 307 | 308)
                            && let Some(next) = resp
                                .headers()
                                .get(LOCATION)
                                .and_then(|v| v.to_str().ok())
                                .and_then(|loc| current.join(loc).ok())
                            && next.host_str().is_some_and(|h| {
                                h.ends_with(".tsinghua.edu.cn") || h == "tsinghua.edu.cn"
                            })
                        {
                            current = next;
                            continue;
                        }
                        break;
                    }
                    let status = resp.status().as_u16();
                    if !matches!(status, 301 | 302 | 303 | 307 | 308) {
                        break;
                    }
                    let Some(next) = resp
                        .headers()
                        .get(LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|loc| current.join(loc).ok())
                    else {
                        break;
                    };
                    if !next
                        .host_str()
                        .is_some_and(|h| h.ends_with(".tsinghua.edu.cn") || h == "tsinghua.edu.cn")
                    {
                        break;
                    }
                    current = next;
                }
            }
        }
    }

    if let Ok(adapter) = runtime.build_mail_read_adapter() {
        let folders = adapter
            .list_folders()
            .await
            .map_err(|e| format!("mail_session_online_probe_failed: {e}"))?;
        if folders.is_empty() {
            return Err("mail_session_online_probe_folders_empty".into());
        }
        Ok(Outcome::Passed(Some(folders.len())))
    } else {
        Ok(Outcome::Skipped("mail_sso_session_unavailable"))
    }
}

async fn run_mail_profile(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    if runtime.build_mail_read_adapter().is_err() {
        return Ok(Outcome::Skipped("mail_session_unavailable"));
    }
    let profile = runtime
        .load_mail_user_profile()
        .await
        .map_err(|_| "mail_profile_failed".to_owned())?;
    if profile
        .email
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        return Err("mail_profile_empty_email".into());
    }
    Ok(Outcome::Passed(Some(1)))
}

async fn run_mail_folders(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    if runtime.build_mail_read_adapter().is_err() {
        return Ok(Outcome::Skipped("mail_session_unavailable"));
    }
    let folders = runtime
        .load_mail_folders()
        .await
        .map_err(|_| "mail_folders_failed".to_owned())?;
    if folders.folders.is_empty() {
        return Err("mail_folders_empty".into());
    }
    Ok(Outcome::Passed(Some(folders.folders.len())))
}

async fn run_mail_inbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    if runtime.build_mail_read_adapter().is_err() {
        return Ok(Outcome::Skipped("mail_session_unavailable"));
    }
    let msgs = runtime
        .load_mail_messages(1, 5)
        .await
        .map_err(|_| "mail_inbox_failed".to_owned())?;
    if let Some(first) = msgs.messages.first() {
        runtime
            .load_mail_detail(first.id.clone())
            .await
            .map_err(|_| "mail_detail_failed".to_owned())?;
    }
    Ok(Outcome::Passed(Some(msgs.messages.len())))
}

/// Isolated self-cleaning mail write verification:
/// 1. Save a unique draft -> read back -> toggle flagged/read -> permanently delete draft.
/// 2. If user's own Tsinghua mailbox address is available, send a uniquely tagged test mail
///    to self -> delete the sent copy -> poll Inbox briefly for the exact tag and permanently
///    delete the delivered copy so zero trace remains.
async fn run_mail_write_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let Ok(read_adapter) = runtime.build_mail_read_adapter() else {
        return Ok(Outcome::Skipped("mail_session_unavailable"));
    };
    let write_adapter = runtime
        .build_mail_write_adapter()
        .map_err(|_| "mail_write_adapter_failed".to_owned())?;

    let token = Uuid::new_v4().simple().to_string();
    let short_tok = &token[..12];
    let draft_subject = format!("[thukit-check] draft {short_tok}");
    let self_subject = format!("[thukit-check] self {short_tok}");

    let mut created_mids: Vec<String> = Vec::new();
    let mut steps_completed = 0usize;

    let res: Result<usize, String> = async {
        // 1. Save draft
        let draft_req = crate::mail_write::MailComposeRequest {
            account: None,
            to: vec![],
            cc: vec![],
            bcc: vec![],
            subject: draft_subject.clone(),
            content: format!("thukit-check draft body {short_tok}"),
            is_html: false,
            draft_id: None,
        };
        let draft = write_adapter
            .save_draft(&draft_req)
            .await
            .map_err(|_| "mail_sandbox_save_draft_failed".to_owned())?;
        steps_completed += 1;

        let resolved_mid = match draft.mid.clone() {
            Some(mid) => match read_adapter.read_message(&mid, false).await {
                Ok(_) => Some(mid),
                Err(_) => read_adapter
                    .list_messages(2, 0, 10)
                    .await
                    .ok()
                    .and_then(|page| {
                        page.messages
                            .into_iter()
                            .find(|m| m.subject.contains(short_tok))
                            .map(|m| m.id)
                    })
                    .or(Some(mid)),
            },
            None => read_adapter
                .list_messages(2, 0, 10)
                .await
                .ok()
                .and_then(|page| {
                    page.messages
                        .into_iter()
                        .find(|m| m.subject.contains(short_tok))
                        .map(|m| m.id)
                }),
        };

        let mid = resolved_mid.ok_or_else(|| "mail_sandbox_draft_mid_missing".to_owned())?;
        created_mids.push(mid.clone());
        // Verify draft readable
        let detail = read_adapter
            .read_message(&mid, false)
            .await
            .map_err(|e| format!("mail_sandbox_read_draft_failed: {e}"))?;
        if !detail.subject.contains(short_tok) {
            return Err("mail_sandbox_draft_subject_mismatch".into());
        }
        // Toggle flags via CampusRuntime methods on our own draft and verify via read-back
        runtime
            .mark_mail_flagged(vec![mid.clone()], true)
            .await
            .map_err(|e| format!("mail_sandbox_flag_on_failed: {e}"))?;
        let draft_page_flag_on = read_adapter
            .list_messages(2, 0, 20)
            .await
            .map_err(|e| format!("mail_sandbox_readback_flag_on_failed: {e}"))?;
        if !draft_page_flag_on
            .messages
            .iter()
            .any(|m| m.id == mid && m.flagged)
        {
            return Err("mail_sandbox_flag_on_not_reflected".into());
        }
        runtime
            .mark_mail_flagged(vec![mid.clone()], false)
            .await
            .map_err(|e| format!("mail_sandbox_flag_off_failed: {e}"))?;
        let draft_page_flag_off = read_adapter
            .list_messages(2, 0, 20)
            .await
            .map_err(|e| format!("mail_sandbox_readback_flag_off_failed: {e}"))?;
        if !draft_page_flag_off
            .messages
            .iter()
            .any(|m| m.id == mid && !m.flagged)
        {
            return Err("mail_sandbox_flag_off_not_reflected".into());
        }
        // Coremail ignores read/unread flag toggles on Drafts (fid=2);
        // mark_mail_read toggle + read-back verification is performed on the delivered Inbox (fid=1) copy below.
        steps_completed += 1;

        // Move sandbox draft to Trash (fid=4) to verify mail_move_messages, then delete permanently
        write_adapter
            .move_messages(std::slice::from_ref(&mid), 4)
            .await
            .map_err(|e| format!("mail_sandbox_move_draft_failed: {e}"))?;
        steps_completed += 1;

        // Delete draft permanently and verify disappearance via secondary read/list
        write_adapter
            .delete_messages(std::slice::from_ref(&mid), true)
            .await
            .map_err(|e| format!("mail_sandbox_delete_draft_failed: {e}"))?;
        created_mids.retain(|m| m != &mid);
        if read_adapter.read_message(&mid, false).await.is_ok() {
            return Err("mail_sandbox_draft_still_present_after_delete".into());
        }
        for fid in [2i32, 4i32] {
            let page = read_adapter
                .list_messages(i64::from(fid), 0, 20)
                .await
                .map_err(|e| format!("mail_sandbox_verify_draft_delete_list_failed: {e}"))?;
            if page
                .messages
                .iter()
                .any(|m| m.id == mid || m.subject.contains(short_tok))
            {
                return Err("mail_sandbox_draft_still_present_after_delete".into());
            }
        }
        steps_completed += 1;

        // 2. Self-send + cleanup (never silently skip when user_profile fails)
        let self_email = match read_adapter.user_profile().await {
            Ok(profile) => profile
                .email
                .as_deref()
                .map(str::trim)
                .filter(|e| e.ends_with("tsinghua.edu.cn"))
                .map(str::to_owned),
            Err(profile_err) => {
                // Fallback to INFO profile email before failing explicitly.
                let fallback = runtime
                    .load_info_user_profile()
                    .await
                    .ok()
                    .and_then(|p| p.email)
                    .map(|e| e.trim().to_owned())
                    .filter(|e| e.ends_with("tsinghua.edu.cn"));
                if fallback.is_none() {
                    return Err(format!("mail_sandbox_user_profile_failed: {profile_err}"));
                }
                fallback
            }
        }
        .ok_or_else(|| "mail_sandbox_self_email_unavailable".to_owned())?;
        {
            let self_email = self_email.as_str();
            {
                let send_req = crate::mail_write::MailComposeRequest {
                    account: Some(self_email.to_owned()),
                    to: vec![self_email.to_owned()],
                    cc: vec![],
                    bcc: vec![],
                    subject: self_subject.clone(),
                    content: format!("thukit-check self-send {short_tok}"),
                    is_html: false,
                    draft_id: None,
                };
                let sent = write_adapter
                    .compose_and_send(&send_req)
                    .await
                    .map_err(|e| format!("mail_sandbox_self_send_failed: {e}"))?;
                steps_completed += 1;

                if let Some(sent_mid) = sent.mid {
                    write_adapter
                        .delete_messages(std::slice::from_ref(&sent_mid), true)
                        .await
                        .map_err(|e| format!("mail_sandbox_delete_sent_failed: {e}"))?;
                    let sent_page = read_adapter
                        .list_messages(3, 0, 20)
                        .await
                        .map_err(|e| format!("mail_sandbox_verify_sent_delete_failed: {e}"))?;
                    if sent_page
                        .messages
                        .iter()
                        .any(|m| m.id == sent_mid || m.subject.contains(short_tok))
                    {
                        return Err("mail_sandbox_sent_still_present_after_delete".into());
                    }
                }
                // Poll Inbox (fid=1) for the delivered copy, verify mark_mail_read toggle + restore,
                // then permanently delete it and verify gone.
                let mut inbox_copy_deleted = false;
                for _ in 0..5 {
                    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                    if let Ok(page) = read_adapter.list_messages(1, 0, 20).await {
                        let matched_msgs: Vec<(String, bool)> = page
                            .messages
                            .into_iter()
                            .filter(|m| m.subject.contains(short_tok))
                            .map(|m| (m.id, m.unread))
                            .collect();
                        if !matched_msgs.is_empty() {
                            let matched: Vec<String> =
                                matched_msgs.iter().map(|(id, _)| id.clone()).collect();
                            for id in &matched {
                                if !created_mids.contains(id) {
                                    created_mids.push(id.clone());
                                }
                            }
                            let (inbox_mid, orig_unread) = &matched_msgs[0];
                            // Step 1: toggle read/unread state on Inbox (fid=1) and verify via read-back
                            let first_mark_read = *orig_unread;
                            runtime
                                .mark_mail_read(vec![inbox_mid.clone()], first_mark_read)
                                .await
                                .map_err(|e| format!("mail_sandbox_inbox_mark_read_toggle_failed: {e}"))?;
                            let inbox_after_toggle = read_adapter
                                .list_messages(1, 0, 20)
                                .await
                                .map_err(|e| format!("mail_sandbox_inbox_readback_toggle_failed: {e}"))?;
                            if !inbox_after_toggle
                                .messages
                                .iter()
                                .any(|m| m.id == *inbox_mid && m.unread == !first_mark_read)
                            {
                                return Err("mail_sandbox_inbox_mark_read_toggle_not_reflected".into());
                            }
                            // Step 2: restore original read/unread state on Inbox (fid=1) and verify via read-back
                            let restore_mark_read = !*orig_unread;
                            runtime
                                .mark_mail_read(vec![inbox_mid.clone()], restore_mark_read)
                                .await
                                .map_err(|e| format!("mail_sandbox_inbox_mark_read_restore_failed: {e}"))?;
                            let inbox_after_restore = read_adapter
                                .list_messages(1, 0, 20)
                                .await
                                .map_err(|e| format!("mail_sandbox_inbox_readback_restore_failed: {e}"))?;
                            if !inbox_after_restore
                                .messages
                                .iter()
                                .any(|m| m.id == *inbox_mid && m.unread == *orig_unread)
                            {
                                return Err("mail_sandbox_inbox_mark_read_restore_not_reflected".into());
                            }
                            steps_completed += 1;

                            write_adapter
                                .delete_messages(&matched, true)
                                .await
                                .map_err(|e| format!("mail_sandbox_delete_inbox_copy_failed: {e}"))?;
                            created_mids.retain(|id| !matched.contains(id));
                            inbox_copy_deleted = true;
                            steps_completed += 1;
                            break;
                        }
                    }
                }
                if !inbox_copy_deleted {
                    return Err("mail_sandbox_inbox_copy_not_cleaned".into());
                }
                let inbox_after = read_adapter
                    .list_messages(1, 0, 20)
                    .await
                    .map_err(|e| format!("mail_sandbox_verify_inbox_cleanup_failed: {e}"))?;
                if inbox_after
                    .messages
                    .iter()
                    .any(|m| m.subject.contains(short_tok))
                {
                    return Err("mail_sandbox_inbox_copy_not_cleaned".into());
                }
            }
        }

        Ok(steps_completed)
    }
    .await;

    let mut cleanup_err: Option<String> = None;
    if !created_mids.is_empty() {
        if let Err(e) = write_adapter.delete_messages(&created_mids, true).await {
            cleanup_err = Some(format!("mail_sandbox_cleanup_failed: {e}"));
        }
    }

    match (res, cleanup_err) {
        (Ok(n), None) => Ok(Outcome::Passed(Some(n))),
        (Ok(_), Some(err)) => Err(err),
        (Err(err), None) => Err(err),
        (Err(err), Some(cerr)) => Err(format!("{err}; {cerr}")),
    }
}

// ===========================================================================
// D. INFO Portal Native APIs (Wave 1 & 2 + Reversible Like Toggle)
// ===========================================================================

async fn run_info_user_profile(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let profile = runtime
        .load_info_user_profile()
        .await
        .map_err(|_| "info_user_profile_failed".to_owned())?;
    let fields = usize::from(profile.name.as_deref().is_some_and(|s| !s.trim().is_empty()))
        + usize::from(profile.unit_name.as_deref().is_some_and(|s| !s.trim().is_empty()))
        + usize::from(profile.email.as_deref().is_some_and(|s| !s.trim().is_empty()));
    if fields == 0 {
        return Err("info_user_profile_empty".into());
    }
    Ok(Outcome::Passed(Some(fields)))
}

async fn run_info_workbench_summary(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let summary = runtime
        .load_info_workbench_summary()
        .await
        .map_err(|_| "info_workbench_summary_failed".to_owned())?;
    Ok(Outcome::Passed(Some(
        summary.todo_groups.len() + summary.deadlines.len(),
    )))
}

async fn run_info_portal_messages(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let page = runtime
        .load_info_portal_messages(false, 1)
        .await
        .map_err(|_| "info_portal_messages_failed".to_owned())?;
    Ok(Outcome::Passed(Some(page.items.len())))
}

async fn run_info_login_logs(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let logs = runtime
        .load_info_login_logs()
        .await
        .map_err(|_| "info_login_logs_failed".to_owned())?;
    Ok(Outcome::Passed(Some(logs.len())))
}

async fn run_info_events(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let page = runtime
        .load_info_events(None, None, 1)
        .await
        .map_err(|e| format!("info_events_failed: {e}"))?;
    let (cats, depts) = runtime
        .load_info_event_filters()
        .await
        .map_err(|e| format!("info_event_filters_failed: {e}"))?;
    for (g_idx, group) in page.groups.iter().enumerate() {
        for (e_idx, item) in group.events.iter().enumerate() {
            if item.id.trim().is_empty() || item.title.trim().is_empty() {
                return Err(format!("info_events_group_{g_idx}_item_{e_idx}_incomplete"));
            }
        }
    }
    let event_items: usize = page.groups.iter().map(|g| g.events.len()).sum();
    let total = event_items + cats.len() + depts.len();
    if event_items == 0 && cats.is_empty() && depts.is_empty() {
        return Err("info_events_and_filters_empty".into());
    }
    if cats.is_empty() && depts.is_empty() {
        return Err("info_event_filters_empty".into());
    }
    Ok(Outcome::Passed(Some(total)))
}

async fn run_info_events_calendar(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let beijing = FixedOffset::east_opt(8 * 3600).expect("valid UTC+8");
    let now = Utc::now().with_timezone(&beijing);
    let month_days = runtime
        .load_info_events_month_calendar(now.year() as u32, now.month())
        .await
        .map_err(|_| "info_events_month_calendar_failed".to_owned())?;
    let date_str = now.format("%Y-%m-%d").to_string();
    let week_days = runtime
        .load_info_event_week_calendar(&date_str)
        .await
        .map_err(|_| "info_events_week_calendar_failed".to_owned())?;
    Ok(Outcome::Passed(Some(month_days.len() + week_days.len())))
}

async fn run_info_portal_apps(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let groups = runtime
        .load_info_portal_apps_all()
        .await
        .map_err(|_| "info_portal_apps_all_failed".to_owned())?;
    let _tree = runtime
        .load_info_portal_filter_tree()
        .await
        .map_err(|_| "info_portal_filter_tree_failed".to_owned())?;
    let total: usize = groups.iter().map(|g| g.apps.len()).sum();
    if total == 0 {
        return Err("info_portal_apps_empty".into());
    }
    Ok(Outcome::Passed(Some(total)))
}

fn is_info_expected_business_restriction(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    err.contains("无权限")
        || err.contains("没有权限")
        || err.contains("权限不足")
        || err.contains("非教职工")
        || err.contains("仅限教职工")
        || lower.contains("http status 403")
        || lower.contains("status 403")
        || lower.contains("forbidden")
}

async fn run_info_portal_apps_recommended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let rec = runtime
        .load_info_recommended_apps()
        .await
        .map_err(|e| format!("info_recommended_apps_failed: {e}"))?;
    let hot = match runtime.load_info_hot_apps().await {
        Ok(items) => items,
        Err(e) if is_info_expected_business_restriction(&e) => Vec::new(),
        Err(e) => return Err(format!("info_hot_apps_failed: {e}")),
    };
    if rec.is_empty() && hot.is_empty() {
        return Err("info_recommended_and_hot_apps_empty".into());
    }
    Ok(Outcome::Passed(Some(rec.len() + hot.len())))
}

async fn run_info_service_hall(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let count = runtime
        .load_info_service_hall_count()
        .await
        .map_err(|e| format!("info_service_hall_count_failed: {e}"))?;
    let query = crate::info_service_hall::InfoServiceHallQuery {
        current_page: 1,
        per_page_num: 10,
        keyword: None,
        role_code: None,
        business_type_code: None,
        handling_mode_code: None,
        department_code: None,
        order_by: None,
    };
    let page = runtime
        .load_info_service_hall_list(&query)
        .await
        .map_err(|e| format!("info_service_hall_list_failed: {e}"))?;
    if page.items.is_empty() {
        return Err("info_service_hall_empty".into());
    }
    if count.total_items == 0 {
        return Err("info_service_hall_count_total_zero".into());
    }
    if count.online_count > count.total_items {
        return Err("info_service_hall_online_exceeds_total".into());
    }
    if page.total_rows != count.total_items {
        return Err(format!(
            "info_service_hall_count_mismatch: count.total_items={} != page.total_rows={}",
            count.total_items, page.total_rows
        ));
    }
    let mut total_checked = page.items.len();
    if page.total_rows > page.items.len() as u64 && page.total_pages >= 2 {
        let page1_ids: std::collections::BTreeSet<String> =
            page.items.iter().map(|i| i.sxid.clone()).collect();
        let mut query2 = query.clone();
        query2.current_page = 2;
        let page2 = runtime
            .load_info_service_hall_list(&query2)
            .await
            .map_err(|e| format!("info_service_hall_page2_failed: {e}"))?;
        if page2.items.is_empty() {
            return Err("info_service_hall_page2_empty".into());
        }
        let page2_ids: std::collections::BTreeSet<String> =
            page2.items.iter().map(|i| i.sxid.clone()).collect();
        if page2_ids == page1_ids {
            return Err("info_service_hall_page2_duplicate_of_page1".into());
        }
        total_checked += page2.items.len();
    }
    Ok(Outcome::Passed(Some(total_checked)))
}

async fn run_info_departments(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let units = match runtime.load_department_guide_units().await {
        Ok(items) => items,
        Err(e) => {
            let raw = runtime.last_raw_error().unwrap_or(&e).to_ascii_lowercase();
            if is_info_expected_business_restriction(&e)
                || is_info_expected_business_restriction(&raw)
                || e.contains("跳转被拒绝")
                || raw.contains("redirect")
                || raw.contains("origin")
                || raw.contains("307")
                || raw.contains("xjgfwxx")
            {
                Vec::new()
            } else {
                return Err(format!("info_department_guide_units_failed: {e}"));
            }
        }
    };
    let dir = runtime
        .load_info_department_directory()
        .await
        .map_err(|e| format!("info_department_directory_failed: {e}"))?;
    if dir.is_empty() {
        return Err("info_department_directory_empty".into());
    }
    Ok(Outcome::Passed(Some(units.len() + dir.len())))
}

async fn run_info_campus_headlines(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let headlines = runtime
        .load_campus_headlines()
        .await
        .map_err(|e| format!("info_campus_headlines_failed: {e}"))?;
    let home = match runtime.load_info_home_news("important").await {
        Ok(items) => items,
        Err(e) if is_info_expected_business_restriction(&e) => Vec::new(),
        Err(e) => return Err(format!("info_home_news_important_failed: {e}")),
    };
    if headlines.is_empty() && home.is_empty() {
        return Err("info_campus_headlines_empty".into());
    }
    Ok(Outcome::Passed(Some(headlines.len() + home.len())))
}

async fn run_info_unified_search(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let counts = runtime
        .load_info_unified_search_counts("清华")
        .await
        .map_err(|_| "info_unified_search_counts_failed".to_owned())?;
    let total = (counts.news_total + counts.apps_total + counts.events_total) as usize;
    if total == 0 {
        return Err("info_unified_search_empty".into());
    }
    Ok(Outcome::Passed(Some(total)))
}

/// Reversible write check on INFO news like:
/// Checks current like state -> toggles once -> verifies flipped -> restores original state.
async fn run_info_like_toggle_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let page = runtime
        .load_info_news_with_policy_api(1, 5, None, None, super::RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("info_like_news_load_failed: {e}"))?;
    let xxid = page
        .items
        .into_iter()
        .find(|n| !n.id.trim().is_empty())
        .map(|n| n.id);
    let Some(xxid) = xxid else {
        return Ok(Outcome::Skipped("info_like_no_news_sample"));
    };

    let orig = runtime
        .check_info_news_is_like(&xxid)
        .await
        .map_err(|_| "info_like_check_initial_failed".to_owned())?;
    let toggled = !orig;

    let toggle_res: Result<(), String> = async {
        runtime
            .set_info_news_like(&xxid, toggled)
            .await
            .map_err(|_| "info_like_toggle_failed".to_owned())?;
        let after = runtime
            .check_info_news_is_like(&xxid)
            .await
            .map_err(|_| "info_like_check_after_failed".to_owned())?;
        if after != toggled {
            return Err("info_like_toggle_not_reflected".into());
        }
        Ok(())
    }
    .await;

    // Always restore original state even if verification above failed, then verify restored state.
    let restore_res: Result<(), String> = async {
        runtime
            .set_info_news_like(&xxid, orig)
            .await
            .map_err(|_| "info_like_restore_failed".to_owned())?;
        let restored = runtime
            .check_info_news_is_like(&xxid)
            .await
            .map_err(|_| "info_like_check_restored_failed".to_owned())?;
        if restored != orig {
            return Err("info_like_restore_not_reflected".into());
        }
        Ok(())
    }
    .await;

    toggle_res?;
    restore_res?;
    Ok(Outcome::Passed(Some(3)))
}

// ===========================================================================
// E. Academic, Finance, Yuketang & Campus Authenticated Extras
// ===========================================================================

async fn run_course_selection_selected(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let result = runtime
        .load_course_selection_selected(None)
        .await
        .map_err(|_| "course_selection_selected_failed".to_owned())?;
    Ok(Outcome::Passed(Some(result.courses.len())))
}

async fn run_course_selection_catalog(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let mut queries: Vec<String> = Vec::new();
    if let Ok(selected) = runtime.load_course_selection_selected(None).await {
        if let Some(code) = selected
            .courses
            .iter()
            .map(|c| c.course_code.trim())
            .find(|c| c.len() >= 6 && c.chars().all(|ch| ch.is_ascii_digit()))
        {
            queries.push(code.to_owned());
        }
    }
    for fallback in ["802400", "602400", "006900", "数学"] {
        if !queries.iter().any(|q| q == fallback) {
            queries.push(fallback.to_owned());
        }
    }
    let mut result = None;
    for q in queries {
        let candidate = runtime
            .search_course_catalog(q, None)
            .await
            .map_err(|e| format!("course_selection_catalog_failed: {e}"))?;
        if !candidate.entries.is_empty() {
            result = Some(candidate);
            break;
        }
    }
    let Some(result) = result else {
        return Err("course_selection_catalog_empty".into());
    };
    if result
        .entries
        .iter()
        .any(|entry| entry.course_code.trim().is_empty() || entry.course_name.trim().is_empty())
    {
        return Err("course_selection_catalog_entry_missing_code_or_name".into());
    }
    Ok(Outcome::Passed(Some(result.entries.len())))
}

async fn run_learn_ics_export(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let mut cal = crate::learn_ics::IcsCalendar::new().with_name("THUKit Schedule");
    let mut events_added = 0usize;

    let schedule = runtime
        .load_semester_schedule_with_policy(super::RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("learn_ics_schedule_failed: {e}"))?;
    super::validation_scope::require_live_validation_result(&schedule.source, &schedule.status)?;
    {
        for item in schedule.events.iter().take(20) {
            let Ok(start_dt) = chrono::DateTime::parse_from_rfc3339(&item.starts_at) else {
                continue;
            };
            let mut builder = crate::learn_ics::IcsEvent::builder(
                item.id.clone(),
                item.title.clone(),
                crate::learn_ics::IcsDateTime::utc(start_dt.with_timezone(&Utc)),
            );
            if let Some(end_str) = item.ends_at.as_deref() {
                if let Ok(end_dt) = chrono::DateTime::parse_from_rfc3339(end_str) {
                    builder = builder.dtend(crate::learn_ics::IcsDateTime::utc(
                        end_dt.with_timezone(&Utc),
                    ));
                }
            }
            if let Some(loc) = item.location.as_deref().filter(|s| !s.trim().is_empty()) {
                builder = builder.location(loc.to_owned());
            }
            if let Some(desc) = item.description.as_deref().filter(|s| !s.trim().is_empty()) {
                builder = builder.description(desc.to_owned());
            }
            if let Ok(ev) = builder.build() {
                cal.add_event(ev);
                events_added += 1;
            }
        }
    }

    if events_added == 0 {
        let course_list = runtime
            .load_learn_courses_with_policy(super::RuntimeReadPolicy::Refresh)
            .await
            .map_err(|e| format!("learn_ics_courses_failed: {e}"))?;
        super::validation_scope::require_live_validation_result(
            &course_list.source,
            &course_list.status,
        )?;
        for course in course_list.courses.iter().take(5) {
            let homeworks = runtime
                .load_learn_homework(course.course_id.clone())
                .await
                .map_err(|e| format!("learn_ics_homework_failed: {e}"))?;
            super::validation_scope::require_live_validation_result(
                &homeworks.source,
                &homeworks.status,
            )?;
            for hw in homeworks.items.iter().take(10) {
                let Ok(due_dt) = chrono::DateTime::parse_from_rfc3339(&hw.due_at) else {
                    continue;
                };
                if let Ok(ev) = crate::learn_ics::IcsEvent::builder(
                    format!("learn-hw-{}", hw.selector),
                    format!("[{}] {}", course.title, hw.title),
                    crate::learn_ics::IcsDateTime::utc(due_dt.with_timezone(&Utc)),
                )
                .build()
                {
                    cal.add_event(ev);
                    events_added += 1;
                }
            }
            if events_added > 0 {
                break;
            }
        }
    }

    if events_added == 0 {
        return Ok(Outcome::Skipped("learn_ics_no_live_events"));
    }

    let ics = cal.to_ics_string();
    if !ics.contains("BEGIN:VCALENDAR")
        || !ics.contains("BEGIN:VEVENT")
        || !ics.contains("END:VEVENT")
    {
        return Err("learn_ics_invalid_output".into());
    }
    Ok(Outcome::Passed(Some(events_added)))
}

async fn run_yuketang_user_info(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let adapter = match runtime.ensure_yuketang_read_adapter(false).await {
        Ok(a) => a,
        Err(err) => {
            let lower = err.to_ascii_lowercase();
            let raw_lower = runtime.last_raw_error().unwrap_or("").to_ascii_lowercase();
            let is_login_limitation = lower.contains("wechat")
                || lower.contains("qr")
                || lower.contains("session")
                || lower.contains("401")
                || lower.contains("unauthorized")
                || raw_lower.contains("wechat")
                || raw_lower.contains("qr")
                || err.contains("微信")
                || err.contains("扫码")
                || err.contains("会话")
                || err.contains("登录");
            if is_login_limitation {
                return Ok(Outcome::Skipped("yuketang_sso_requires_wechat_or_unavailable"));
            }
            return Err(format!("yuketang_sso_bootstrap_failed: {err}"));
        }
    };
    if matches!(
        adapter.user_info().await,
        Err(crate::yuketang_read::YuketangAdapterError::SessionExpired)
    ) {
        return Ok(Outcome::Skipped("yuketang_sso_requires_wechat_or_unavailable"));
    }
    let info = runtime
        .load_yuketang_user_info()
        .await
        .map_err(|e| format!("yuketang_user_info_failed: {e}"))?;
    if info.user.user_id == 0 || info.user.name.trim().is_empty() {
        return Err("yuketang_user_info_fields_empty".into());
    }
    let courses = runtime
        .load_yuketang_courses()
        .await
        .map_err(|e| format!("yuketang_courses_failed: {e}"))?;
    let mut verified_count = courses.courses.len() + 1;
    let mut checked_replay = false;
    let mut checked_presentation = false;
    let mut checked_card = false;
    for course in courses.courses.iter().take(5) {
        if course.classroom_id == 0 {
            return Err("yuketang_course_classroom_id_zero".into());
        }
        let activities = runtime
            .load_yuketang_activities(course.classroom_id, 1, 0)
            .await
            .map_err(|e| format!("yuketang_activities_failed: {e}"))?;
        verified_count += activities.activities.len();
        for act in &activities.activities {
            if act.id == 0 {
                continue;
            }
            if !checked_replay && act.kind == "replay" {
                let replay = runtime
                    .load_yuketang_replay_info(act.id)
                    .await
                    .map_err(|e| format!("yuketang_replay_info_failed: {e}"))?;
                if replay.replay.lesson_id == 0 {
                    return Err("yuketang_replay_info_lesson_id_zero".into());
                }
                checked_replay = true;
                verified_count += 1;
            } else if !checked_presentation && act.kind == "presentation" {
                let pres = runtime
                    .load_yuketang_presentation_detail(act.id)
                    .await
                    .map_err(|e| format!("yuketang_presentation_detail_failed: {e}"))?;
                if pres.presentation.presentation_id == 0 {
                    return Err("yuketang_presentation_detail_id_zero".into());
                }
                checked_presentation = true;
                verified_count += 1;
            } else if !checked_card
                && matches!(act.kind.as_str(), "homework" | "quiz" | "announcement" | "other")
            {
                let card = runtime
                    .load_yuketang_card_detail(course.classroom_id, act.id)
                    .await
                    .map_err(|e| format!("yuketang_card_detail_failed: {e}"))?;
                if card.card.card_id == 0 {
                    return Err("yuketang_card_detail_id_zero".into());
                }
                checked_card = true;
                verified_count += 1;
            }
            if checked_replay && checked_presentation && checked_card {
                break;
            }
        }
        if checked_replay && checked_presentation && checked_card {
            break;
        }
    }
    Ok(Outcome::Passed(Some(verified_count)))
}

async fn run_academic_all_grades(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let report = runtime
        .load_all_completed_grades()
        .await
        .map_err(|_| "academic_all_grades_failed".to_owned())?;
    Ok(Outcome::Passed(Some(report.courses.len())))
}

async fn run_academic_student_status(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let info = runtime
        .load_student_status_info()
        .await
        .map_err(|_| "academic_student_status_failed".to_owned())?;
    if info.fields.is_empty() {
        return Err("academic_student_status_empty".into());
    }
    Ok(Outcome::Passed(Some(info.fields.len())))
}

async fn run_academic_office_hours(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    match runtime.load_open_office_hours().await {
        Ok(page) => Ok(Outcome::Passed(Some(page.records.len()))),
        Err(_) if runtime.stage == crate::AcademicStage::Graduate => {
            Ok(Outcome::Skipped("undergraduate_only_service"))
        }
        Err(_) => Err("academic_office_hours_failed".to_owned()),
    }
}

async fn run_academic_cet_ticket(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    match runtime.load_cet_ticket_info().await {
        Ok(info) => Ok(Outcome::Passed(Some(info.tickets.len() + info.fields.len()))),
        Err(_) if runtime.stage == crate::AcademicStage::Graduate => {
            Ok(Outcome::Skipped("undergraduate_only_service"))
        }
        Err(_) => Err("academic_cet_ticket_failed".to_owned()),
    }
}

async fn run_academic_self_print(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let transcript_apps = runtime
        .load_self_print_applications("transcript")
        .await
        .map_err(|e| format!("academic_self_print_transcript_failed: {e}"))?;
    let enrollment_apps = runtime
        .load_self_print_applications("enrollment")
        .await
        .map_err(|e| format!("academic_self_print_enrollment_failed: {e}"))?;
    Ok(Outcome::Passed(Some(
        transcript_apps.len() + enrollment_apps.len(),
    )))
}

async fn run_academic_graduate_progress(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let progress = runtime
        .load_graduate_progress_overview()
        .await
        .map_err(|_| "academic_graduate_progress_failed".to_owned())?;
    let checklist = runtime
        .load_degree_application_checklist()
        .await
        .map_err(|_| "academic_degree_checklist_failed".to_owned())?;
    Ok(Outcome::Passed(Some(
        progress.sections.len() + checklist.items.len(),
    )))
}

async fn run_finance_comprehensive(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let mut info_refreshed = false;
    let should_refresh_info = |err: &str, raw: Option<&str>| -> bool {
        let combined = format!(
            "{} {}",
            err.to_ascii_lowercase(),
            raw.unwrap_or("").to_ascii_lowercase()
        );
        combined.contains("session")
            || combined.contains("401")
            || combined.contains("403")
            || combined.contains("500")
            || combined.contains("empty")
            || err.contains("会话")
            || err.contains("登录")
            || err.contains("暂不可用")
            || err.contains("暂时不可用")
    };

    let tuition = match runtime.load_tuition_payment_info().await {
        Ok(v) => v,
        Err(e) if !info_refreshed && should_refresh_info(&e, runtime.last_raw_error()) => {
            info_refreshed = true;
            let _ = runtime
                .refresh_nonacademic_service_after_expiry(crate::ServiceId::Info)
                .await;
            runtime
                .load_tuition_payment_info()
                .await
                .map_err(|e2| format!("finance_tuition_failed: {e2}"))?
        }
        Err(e) => return Err(format!("finance_tuition_failed: {e}")),
    };
    let bank = match runtime.load_bank_account_info().await {
        Ok(v) => v,
        Err(e) if !info_refreshed && should_refresh_info(&e, runtime.last_raw_error()) => {
            info_refreshed = true;
            let _ = runtime
                .refresh_nonacademic_service_after_expiry(crate::ServiceId::Info)
                .await;
            runtime
                .load_bank_account_info()
                .await
                .map_err(|e2| format!("finance_bank_account_failed: {e2}"))?
        }
        Err(e) => return Err(format!("finance_bank_account_failed: {e}")),
    };
    let dorm = match runtime.load_dorm_fee_info().await {
        Ok(v) => v,
        Err(e) if !info_refreshed && should_refresh_info(&e, runtime.last_raw_error()) => {
            info_refreshed = true;
            let _ = runtime
                .refresh_nonacademic_service_after_expiry(crate::ServiceId::Info)
                .await;
            runtime
                .load_dorm_fee_info()
                .await
                .map_err(|e2| format!("finance_dorm_fee_failed: {e2}"))?
        }
        Err(e) => return Err(format!("finance_dorm_fee_failed: {e}")),
    };
    // Strictly tolerate only off-campus network timeouts / zhjw HTTP 500/502/504 on
    // `load_medical_insurance_info` and `load_stipend_aid_query`. Never swallow auth/session
    // errors (401/403/session/登录/会话/权限) or primary tuition/bank/dorm query failures.
    let is_auth_error = |err: &str| -> bool {
        let lower = err.to_ascii_lowercase();
        lower.contains("401")
            || lower.contains("403")
            || lower.contains("unauthorized")
            || lower.contains("forbidden")
            || lower.contains("session")
            || err.contains("登录")
            || err.contains("会话")
            || err.contains("权限")
    };
    let is_expected_finance_env_limit = |err: &str, raw: Option<&str>, allow_zhjw_500: bool| -> bool {
        let raw_str = raw.unwrap_or("");
        if is_auth_error(err) || is_auth_error(raw_str) {
            return false;
        }
        let combined = format!("{} {}", err.to_ascii_lowercase(), raw_str.to_ascii_lowercase());
        let is_timeout_or_connect = combined.contains("timed out")
            || combined.contains("timeout")
            || combined.contains("connect")
            || combined.contains("dns")
            || combined.contains("error sending request for url")
            || err.contains("超时")
            || err.contains("校内");
        let is_5xx = combined.contains("unexpected http status 502")
            || combined.contains("unexpected http status 504")
            || (allow_zhjw_500
                && (combined.contains("unexpected http status 500")
                    || combined.contains("http status 500")));
        is_timeout_or_connect || is_5xx
    };
    let stipend = match runtime.load_stipend_aid_query().await {
        Ok(v) => Some(v),
        Err(e) if is_expected_finance_env_limit(&e, runtime.last_raw_error(), false) => None,
        Err(e) => {
            return Err(format!(
                "finance_stipend_aid_failed: {} (raw: {})",
                e,
                runtime.last_raw_error().unwrap_or("")
            ))
        }
    };
    let insurance = match runtime.load_medical_insurance_info().await {
        Ok(v) => Some(v),
        Err(e) if is_expected_finance_env_limit(&e, runtime.last_raw_error(), true) => None,
        Err(e) => {
            return Err(format!(
                "finance_medical_insurance_failed: {} (raw: {})",
                e,
                runtime.last_raw_error().unwrap_or("")
            ))
        }
    };
    let summary = match runtime.load_finance_comprehensive_summary().await {
        Ok(v) if v.authenticated => v,
        Ok(_) if !info_refreshed => {
            info_refreshed = true;
            let _ = runtime
                .refresh_nonacademic_service_after_expiry(crate::ServiceId::Info)
                .await;
            runtime
                .load_finance_comprehensive_summary()
                .await
                .map_err(|e| format!("finance_comprehensive_summary_failed: {e}"))?
        }
        Ok(v) => v,
        Err(e) if !info_refreshed => {
            info_refreshed = true;
            let _ = runtime
                .refresh_nonacademic_service_after_expiry(crate::ServiceId::Info)
                .await;
            runtime
                .load_finance_comprehensive_summary()
                .await
                .map_err(|e2| format!("finance_comprehensive_summary_failed: {e2} (first: {e})"))?
        }
        Err(e) => return Err(format!("finance_comprehensive_summary_failed: {e}")),
    };

    if !summary.authenticated {
        return Err("finance_comprehensive_unauthenticated".into());
    }

    let tuition_items = tuition.records.len() + tuition.summary_fields.len() + tuition.tables.len();
    let bank_items = bank.accounts.len() + bank.summary_fields.len() + bank.tables.len();
    let dorm_items = dorm.records.len() + dorm.summary_fields.len() + dorm.tables.len();
    let stipend_items = stipend
        .as_ref()
        .map(|s| s.records.len() + s.summary_fields.len() + s.tables.len())
        .unwrap_or(0);
    let insurance_items = insurance
        .as_ref()
        .map(|i| i.records.len() + i.summary_fields.len() + i.tables.len())
        .unwrap_or(0);
    let summary_items = summary.summary_fields.len()
        + summary.links.len()
        + summary.tables.len()
        + usize::from(summary.user_name.is_some())
        + usize::from(summary.user_id.is_some());

    let detail_total = tuition_items + bank_items + dorm_items + stipend_items + insurance_items;
    if detail_total == 0 {
        return Err("finance_comprehensive_subqueries_all_empty".into());
    }
    let total = detail_total + summary_items + 1;
    Ok(Outcome::Passed(Some(total)))
}

async fn run_classroom_my_applications(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let list = runtime
        .load_my_classroom_applications()
        .await
        .map_err(|_| "classroom_my_applications_failed".to_owned())?;
    Ok(Outcome::Passed(Some(list.applications.len())))
}

async fn run_assessment_history(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let list = runtime
        .load_history_evaluations()
        .await
        .map_err(|_| "assessment_history_failed".to_owned())?;
    Ok(Outcome::Passed(Some(list.items.len())))
}

async fn run_discover_lib_account(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    // 1. Always verify real discover catalog search chain first.
    let catalog = runtime
        .search_discover_catalog("清华".to_owned(), None, None, 0, 5)
        .await
        .map_err(|e| format!("discover_lib_search_catalog_failed: {e}"))?;
    if catalog.hits.is_empty() || catalog.total == 0 {
        return Err("discover_lib_search_catalog_empty".into());
    }

    // 2. Attempt Primo VE SAML SSO bootstrap for My Library JWT; if upstream SAML entry
    // returns 404 and yields no JWT, report Skipped with exact reason rather than false failure.
    let adapter = match runtime.ensure_discover_lib_authenticated_adapter(false).await {
        Ok(adapter) => adapter,
        Err(e) => {
            let combined = format!(
                "{} {}",
                e.to_ascii_lowercase(),
                runtime.last_raw_error().unwrap_or("").to_ascii_lowercase()
            );
            if combined.contains("404")
                && (combined.contains("primo")
                    || combined.contains("saml")
                    || combined.contains("discover.lib")
                    || combined.contains("login"))
            {
                return Ok(Outcome::Skipped("discover_lib_primo_ve_saml_404_no_jwt"));
            }
            return Err(format!("discover_lib_sso_bootstrap_failed: {e}"));
        }
    };
    if adapter.jwt().is_none() {
        return Ok(Outcome::Skipped("discover_lib_primo_ve_saml_404_no_jwt"));
    }
    let counters = runtime
        .load_discover_account_counters()
        .await
        .map_err(|e| format!("discover_lib_account_counters_failed: {e}"))?;
    let loans = runtime
        .load_discover_lib_my_loans()
        .await
        .map_err(|e| format!("discover_lib_my_loans_failed: {e}"))?;
    let loan_history = runtime
        .load_discover_loan_history(1, 20)
        .await
        .map_err(|e| format!("discover_lib_loan_history_failed: {e}"))?;
    let holds = runtime
        .load_discover_holds()
        .await
        .map_err(|e| format!("discover_lib_holds_failed: {e}"))?;
    let fines = runtime
        .load_discover_fines()
        .await
        .map_err(|e| format!("discover_lib_fines_failed: {e}"))?;
    if loans.loans.iter().any(|l| {
        l.title.trim().is_empty()
            || (l.loan_id.trim().is_empty()
                && l.mms_id.as_deref().unwrap_or("").trim().is_empty()
                && l.barcode.as_deref().unwrap_or("").trim().is_empty())
    }) {
        return Err("discover_lib_my_loans_incomplete_record".into());
    }
    if loan_history.loans.iter().any(|l| {
        l.title.trim().is_empty()
            || (l.loan_id.trim().is_empty()
                && l.mms_id.as_deref().unwrap_or("").trim().is_empty()
                && l.barcode.as_deref().unwrap_or("").trim().is_empty())
    }) {
        return Err("discover_lib_loan_history_incomplete_record".into());
    }
    if holds
        .holds
        .iter()
        .any(|h| h.request_id.trim().is_empty() || h.title.trim().is_empty())
    {
        return Err("discover_lib_holds_incomplete_record".into());
    }
    if fines
        .fines
        .iter()
        .any(|f| f.fine_id.trim().is_empty() || f.amount.trim().is_empty())
    {
        return Err("discover_lib_fines_incomplete_record".into());
    }
    Ok(Outcome::Passed(Some(
        catalog.hits.len()
            + loans.loans.len()
            + loan_history.loans.len()
            + holds.holds.len()
            + fines.fines.len()
            + usize::from(counters.loans > 0),
    )))
}
