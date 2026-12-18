//! Student identity classification and API capability matrix.
//!
//! Provides strongly-typed models for distinguishing undergraduate vs. graduate
//! student accounts, strict student-ID / identity-label inference, an
//! authoritative static registry of native APIs and WebView flows with their
//! supported audiences, and pure availability evaluation helpers.

use serde::{Deserialize, Serialize};

/// Canonical student identity kind used for API capability gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudentKind {
    Undergraduate,
    Graduate,
    Unknown,
}

impl StudentKind {
    /// Returns the stable snake_case string representation.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Undergraduate => "undergraduate",
            Self::Graduate => "graduate",
            Self::Unknown => "unknown",
        }
    }

    /// Returns a user-facing Chinese label for diagnostics and error messages.
    pub const fn display_label_zh(&self) -> &'static str {
        match self {
            Self::Undergraduate => "本科生",
            Self::Graduate => "研究生",
            Self::Unknown => "未知身份",
        }
    }

    /// Parses a student kind from canonical English labels or Chinese identity descriptions.
    pub fn from_label(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Self::Unknown;
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "undergraduate" | "undergrad" | "bachelor" => return Self::Undergraduate,
            "graduate" | "grad" | "master" | "doctor" | "phd" => return Self::Graduate,
            "unknown" => return Self::Unknown,
            _ => {}
        }
        infer_student_kind_from_identity_label(trimmed).unwrap_or(Self::Unknown)
    }
}

/// Provenance of the resolved [`StudentKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudentKindSource {
    InfoProfile,
    StudentIdRule,
    RegistrarProbe,
    ExplicitOverride,
    Unknown,
}

impl StudentKindSource {
    /// Returns the stable snake_case string representation.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::InfoProfile => "info_profile",
            Self::StudentIdRule => "student_id_rule",
            Self::RegistrarProbe => "registrar_probe",
            Self::ExplicitOverride => "explicit_override",
            Self::Unknown => "unknown",
        }
    }
}

/// Target student audience supported by an API or WebView flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudentAudience {
    AllStudents,
    UndergraduateOnly,
    GraduateOnly,
}

impl StudentAudience {
    /// Returns the stable snake_case string representation.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::AllStudents => "all_students",
            Self::UndergraduateOnly => "undergraduate_only",
            Self::GraduateOnly => "graduate_only",
        }
    }

    /// Returns a user-facing Chinese label for the required audience.
    pub const fn display_label_zh(&self) -> &'static str {
        match self {
            Self::AllStudents => "全体学生",
            Self::UndergraduateOnly => "本科生",
            Self::GraduateOnly => "研究生",
        }
    }
}

/// Integration surface through which a capability is exposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilitySurface {
    NativeApi,
    WebViewFlow,
}

impl CapabilitySurface {
    /// Returns the stable snake_case string representation.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::NativeApi => "native_api",
            Self::WebViewFlow => "web_view_flow",
        }
    }
}

/// Snapshot of the currently resolved student identity and its provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudentIdentitySnapshot {
    pub kind: StudentKind,
    pub source: StudentKindSource,
    pub student_id: Option<String>,
    pub identity_type_label: Option<String>,
}

/// Static specification of a single API or WebView flow capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiCapabilitySpec {
    pub id: &'static str,
    pub domain: &'static str,
    pub display_name: &'static str,
    pub surface: CapabilitySurface,
    pub audience: StudentAudience,
}

/// Evaluated availability status for a capability given a [`StudentKind`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiCapabilityStatus {
    pub id: String,
    pub domain: String,
    pub display_name: String,
    pub surface: CapabilitySurface,
    pub audience: StudentAudience,
    pub available: bool,
    pub reason: Option<String>,
}

/// Strictly infers [`StudentKind`] from a 10-digit Tsinghua student ID.
///
/// Rules:
/// - Must be exactly 10 ASCII digits after trimming whitespace.
/// - Digits 5–6 (0-based slice `4..6`) in `00..=09` => [`StudentKind::Undergraduate`].
/// - Digits 5–6 in `20..=39` => [`StudentKind::Graduate`].
/// - Any other length (e.g. 8-digit faculty IDs), non-digit characters, or
///   unrecognized code range returns `None`.
pub fn infer_student_kind_from_id(id: &str) -> Option<StudentKind> {
    let trimmed = id.trim();
    if trimmed.len() != 10 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let code: u8 = trimmed[4..6].parse().ok()?;
    match code {
        0..=9 => Some(StudentKind::Undergraduate),
        20..=39 => Some(StudentKind::Graduate),
        _ => None,
    }
}

/// Infers [`StudentKind`] from a Chinese identity label (e.g. from INFO profile).
///
/// Rules:
/// - Labels containing `"教工"`, `"教师"`, or `"职工"` return `None`.
/// - Labels containing `"硕士"`, `"博士"`, or `"研究生"` return `Some(StudentKind::Graduate)`.
/// - Labels containing `"本科"` return `Some(StudentKind::Undergraduate)`.
/// - All other labels return `None`.
pub fn infer_student_kind_from_identity_label(label: &str) -> Option<StudentKind> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("教工") || trimmed.contains("教师") || trimmed.contains("职工") {
        return None;
    }
    if trimmed.contains("硕士") || trimmed.contains("博士") || trimmed.contains("研究生") {
        return Some(StudentKind::Graduate);
    }
    if trimmed.contains("本科") {
        return Some(StudentKind::Undergraduate);
    }
    None
}

/// Authoritative static registry of native APIs and audience-sensitive WebView flows.
pub const API_CAPABILITIES: &[ApiCapabilitySpec] = &[
    // --- UndergraduateOnly: Native APIs ---
    ApiCapabilitySpec {
        id: "physical_exam_result",
        domain: "physical_exam",
        display_name: "体测成绩",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::UndergraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_open_office_hours_json",
        domain: "info",
        display_name: "教师开放交流时间",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::UndergraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_cet_ticket_info_json",
        domain: "info",
        display_name: "四六级准考证",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::UndergraduateOnly,
    },
    ApiCapabilitySpec {
        id: "course_selection_wish_list_json",
        domain: "course_selection",
        display_name: "本科生选课志愿单",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::UndergraduateOnly,
    },
    ApiCapabilitySpec {
        id: "registrar_exam_course",
        domain: "registrar",
        display_name: "本科单科考试安排",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::UndergraduateOnly,
    },
    ApiCapabilitySpec {
        id: "program_full_plan",
        domain: "program",
        display_name: "本科生完整培养方案",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::UndergraduateOnly,
    },
    // --- UndergraduateOnly: WebView Flows ---
    ApiCapabilitySpec {
        id: "undergraduate_course_selection",
        domain: "course_selection",
        display_name: "本科生选课",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::UndergraduateOnly,
    },
    // --- GraduateOnly: Native APIs ---
    ApiCapabilitySpec {
        id: "graduate_full_plan",
        domain: "program",
        display_name: "研究生完整培养计划",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_graduate_personal_plan_json",
        domain: "program",
        display_name: "研究生个人培养计划",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_major_training_plan_json",
        domain: "program",
        display_name: "研究生专业培养方案",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "graduate_progress_overview_json",
        domain: "program",
        display_name: "研究生培养环节",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "graduate_english_transcript_json",
        domain: "registrar",
        display_name: "研究生英文成绩单",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_all_completed_grades_json",
        domain: "registrar",
        display_name: "研究生已修全部成绩",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_student_status_info_json",
        domain: "info",
        display_name: "研究生学籍信息",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_student_photo_bytes",
        domain: "info",
        display_name: "研究生学籍证件照",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_thesis_review_status_json",
        domain: "thesis",
        display_name: "研究生论文评阅状态",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_thesis_defense_info_json",
        domain: "thesis",
        display_name: "研究生论文答辩信息",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_graduation_pre_apply_status_json",
        domain: "graduation",
        display_name: "研究生毕业预申请",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "info_degree_application_checklist_json",
        domain: "graduation",
        display_name: "研究生学位申请清单",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "self_print_applications_json",
        domain: "self_print",
        display_name: "研究生自助打印申请",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "download_self_print_transcript_pdf",
        domain: "self_print",
        display_name: "研究生电子成绩单下载",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "graduate_income_result",
        domain: "finance",
        display_name: "研究生收入对账单",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "bank_graduate_income_summary_json",
        domain: "finance",
        display_name: "研究生资助奖励汇总",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::GraduateOnly,
    },
    // --- GraduateOnly: WebView Flows ---
    ApiCapabilitySpec {
        id: "degree_application",
        domain: "graduation",
        display_name: "学位申请",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "graduate_course_selection",
        domain: "course_selection",
        display_name: "研究生选课",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "graduate_status_change",
        domain: "info",
        display_name: "研究生学籍异动",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "transcript_print_apply",
        domain: "self_print",
        display_name: "成绩单打印申请",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "enrollment_cert_print_apply",
        domain: "self_print",
        display_name: "在学证明打印申请",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "student_social_practice",
        domain: "campus",
        display_name: "研究生社会实践",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::GraduateOnly,
    },
    ApiCapabilitySpec {
        id: "graduate_off_campus_subsidy",
        domain: "finance",
        display_name: "研究生校外住宿补贴",
        surface: CapabilitySurface::WebViewFlow,
        audience: StudentAudience::GraduateOnly,
    },
    // --- AllStudents: Native APIs ---
    ApiCapabilitySpec {
        id: "registrar_semester_schedule",
        domain: "registrar",
        display_name: "学期课表",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "registrar_grades",
        domain: "registrar",
        display_name: "成绩单",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "registrar_exams",
        domain: "registrar",
        display_name: "考试安排",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "program_completion_result",
        domain: "program",
        display_name: "培养方案完成情况",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "course_selection_selected_courses_json",
        domain: "course_selection",
        display_name: "已选课程列表",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "course_selection_search_catalog_json",
        domain: "course_selection",
        display_name: "选课目录检索",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "assessment_list_result",
        domain: "assessment",
        display_name: "教学评估列表",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "learn_courses",
        domain: "learn",
        display_name: "网络学堂课程",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "info_user_profile_json",
        domain: "info",
        display_name: "个人基本信息",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "info_graduation_clearance_status_json",
        domain: "graduation",
        display_name: "离校手续状态",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "bank_payment_ledger_result",
        domain: "finance",
        display_name: "银行发放明细",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "bank_finance_comprehensive_summary_json",
        domain: "finance",
        display_name: "财务综合汇总",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "campus_card_summary",
        domain: "campus_card",
        display_name: "校园卡概览",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "electricity_summary",
        domain: "electricity",
        display_name: "宿舍电费概览",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "library_directory",
        domain: "library",
        display_name: "图书馆馆藏与座位目录",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "classroom_availability",
        domain: "classrooms",
        display_name: "空闲教室查询",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "sports_venues",
        domain: "sports",
        display_name: "体育场馆预约查询",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "cloud_server_info_json",
        domain: "cloud",
        display_name: "清华云盘服务信息",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
    ApiCapabilitySpec {
        id: "mail_messages_json",
        domain: "mail",
        display_name: "清华邮箱邮件列表",
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
    },
];

/// Evaluates whether a capability specification is available for a given [`StudentKind`].
///
/// - [`StudentAudience::AllStudents`] is always available with `reason: None`.
/// - When `kind` is [`StudentKind::Unknown`], audience-restricted capabilities
///   are conservatively marked `available: true` with `reason: Some("student_kind_unknown")`.
/// - When `kind` conflicts with `spec.audience`, returns `available: false` with
///   `reason: Some("requires_undergraduate")` or `Some("requires_graduate")`.
pub fn evaluate_availability(spec: &ApiCapabilitySpec, kind: StudentKind) -> ApiCapabilityStatus {
    let (available, reason) = match (spec.audience, kind) {
        (StudentAudience::AllStudents, _) => (true, None),
        (StudentAudience::UndergraduateOnly, StudentKind::Undergraduate) => (true, None),
        (StudentAudience::GraduateOnly, StudentKind::Graduate) => (true, None),
        (StudentAudience::UndergraduateOnly, StudentKind::Graduate) => {
            (false, Some("requires_undergraduate".to_owned()))
        }
        (StudentAudience::GraduateOnly, StudentKind::Undergraduate) => {
            (false, Some("requires_graduate".to_owned()))
        }
        (
            StudentAudience::UndergraduateOnly | StudentAudience::GraduateOnly,
            StudentKind::Unknown,
        ) => (true, Some("student_kind_unknown".to_owned())),
    };

    ApiCapabilityStatus {
        id: spec.id.to_owned(),
        domain: spec.domain.to_owned(),
        display_name: spec.display_name.to_owned(),
        surface: spec.surface,
        audience: spec.audience,
        available,
        reason,
    }
}

/// Lists capability availability for the given [`StudentKind`], optionally
/// filtered by `domain` (case-insensitive).
pub fn list_api_capabilities(kind: StudentKind, domain: Option<&str>) -> Vec<ApiCapabilityStatus> {
    let domain_filter = domain.map(str::trim).filter(|d| !d.is_empty());
    API_CAPABILITIES
        .iter()
        .filter(|spec| match domain_filter {
            Some(filter) => spec.domain.eq_ignore_ascii_case(filter),
            None => true,
        })
        .map(|spec| evaluate_availability(spec, kind))
        .collect()
}

/// Checks availability of a single `api_id` for the given [`StudentKind`].
///
/// Unknown API IDs not explicitly registered in [`API_CAPABILITIES`] are
/// conservatively treated as [`StudentAudience::AllStudents`] (`available: true`).
pub fn check_api_availability(api_id: &str, kind: StudentKind) -> ApiCapabilityStatus {
    let trimmed = api_id.trim();
    if let Some(spec) = API_CAPABILITIES.iter().find(|spec| spec.id == trimmed) {
        return evaluate_availability(spec, kind);
    }

    ApiCapabilityStatus {
        id: trimmed.to_owned(),
        domain: "unknown".to_owned(),
        display_name: trimmed.to_owned(),
        surface: CapabilitySurface::NativeApi,
        audience: StudentAudience::AllStudents,
        available: true,
        reason: None,
    }
}

/// Formats a structured audience-mismatch error string recognized by `error_sdk`.
///
/// Format:
/// `"audience_not_supported:<api_id>:<required>:<actual>:当前账号为<实际身份>，不支持访问仅限<目标身份>的接口"`
pub fn format_audience_error(
    api_id: &str,
    required: StudentAudience,
    actual: StudentKind,
) -> String {
    format!(
        "audience_not_supported:{}:{}:{}:当前账号为{}，不支持访问仅限{}的接口",
        api_id.trim(),
        required.as_str(),
        actual.as_str(),
        actual.display_label_zh(),
        required.display_label_zh(),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn student_kind_labels_and_serde() {
        assert_eq!(StudentKind::Undergraduate.as_str(), "undergraduate");
        assert_eq!(StudentKind::Graduate.as_str(), "graduate");
        assert_eq!(StudentKind::Unknown.as_str(), "unknown");

        assert_eq!(StudentKind::from_label("undergraduate"), StudentKind::Undergraduate);
        assert_eq!(StudentKind::from_label("UNDERGRAD"), StudentKind::Undergraduate);
        assert_eq!(StudentKind::from_label("本科生"), StudentKind::Undergraduate);
        assert_eq!(StudentKind::from_label("graduate"), StudentKind::Graduate);
        assert_eq!(StudentKind::from_label("硕士研究生"), StudentKind::Graduate);
        assert_eq!(StudentKind::from_label("博士"), StudentKind::Graduate);
        assert_eq!(StudentKind::from_label("教工"), StudentKind::Unknown);
        assert_eq!(StudentKind::from_label("  "), StudentKind::Unknown);

        assert_eq!(
            serde_json::to_string(&StudentKind::Undergraduate).unwrap(),
            "\"undergraduate\""
        );
        assert_eq!(
            serde_json::to_string(&StudentKindSource::StudentIdRule).unwrap(),
            "\"student_id_rule\""
        );
        assert_eq!(
            serde_json::to_string(&StudentAudience::GraduateOnly).unwrap(),
            "\"graduate_only\""
        );
        assert_eq!(
            serde_json::to_string(&CapabilitySurface::WebViewFlow).unwrap(),
            "\"web_view_flow\""
        );

        let snapshot = StudentIdentitySnapshot {
            kind: StudentKind::Graduate,
            source: StudentKindSource::InfoProfile,
            student_id: Some("2023210123".to_owned()),
            identity_type_label: Some("硕士研究生".to_owned()),
        };
        let encoded = serde_json::to_string(&snapshot).unwrap();
        let decoded: StudentIdentitySnapshot = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn infer_student_kind_from_id_strict_rules() {
        // Valid 10-digit undergraduate IDs (digits 5-6 in 00..=09)
        assert_eq!(
            infer_student_kind_from_id("2021000001"),
            Some(StudentKind::Undergraduate)
        );
        assert_eq!(
            infer_student_kind_from_id("2021010123"),
            Some(StudentKind::Undergraduate)
        );
        assert_eq!(
            infer_student_kind_from_id(" 2024099999 "),
            Some(StudentKind::Undergraduate)
        );

        // Valid 10-digit graduate IDs (digits 5-6 in 20..=39)
        assert_eq!(
            infer_student_kind_from_id("2023200001"),
            Some(StudentKind::Graduate)
        );
        assert_eq!(
            infer_student_kind_from_id("2023210123"),
            Some(StudentKind::Graduate)
        );
        assert_eq!(
            infer_student_kind_from_id("2023310456"),
            Some(StudentKind::Graduate)
        );
        assert_eq!(
            infer_student_kind_from_id("2023399999"),
            Some(StudentKind::Graduate)
        );

        // 8-digit faculty IDs must NOT be misclassified as undergraduate
        assert_eq!(infer_student_kind_from_id("20210123"), None);
        assert_eq!(infer_student_kind_from_id("19980001"), None);

        // Unrecognized 10-digit ranges and invalid inputs
        assert_eq!(infer_student_kind_from_id("2021100123"), None);
        assert_eq!(infer_student_kind_from_id("2021400123"), None);
        assert_eq!(infer_student_kind_from_id("2021990123"), None);
        assert_eq!(infer_student_kind_from_id("202101012"), None);
        assert_eq!(infer_student_kind_from_id("20210101234"), None);
        assert_eq!(infer_student_kind_from_id("20210101ab"), None);
        assert_eq!(infer_student_kind_from_id("alice"), None);
        assert_eq!(infer_student_kind_from_id(""), None);
    }

    #[test]
    fn infer_student_kind_from_identity_label_rules() {
        assert_eq!(
            infer_student_kind_from_identity_label("硕士"),
            Some(StudentKind::Graduate)
        );
        assert_eq!(
            infer_student_kind_from_identity_label("全日制博士研究生"),
            Some(StudentKind::Graduate)
        );
        assert_eq!(
            infer_student_kind_from_identity_label("本科生"),
            Some(StudentKind::Undergraduate)
        );
        assert_eq!(infer_student_kind_from_identity_label("教工"), None);
        assert_eq!(infer_student_kind_from_identity_label("在职教师"), None);
        assert_eq!(infer_student_kind_from_identity_label("职工"), None);
        assert_eq!(infer_student_kind_from_identity_label(""), None);
        assert_eq!(infer_student_kind_from_identity_label("校友"), None);
    }

    #[test]
    fn registry_has_unique_ids_and_expected_counts() {
        let mut seen = HashSet::new();
        let mut undergrad_count = 0usize;
        let mut grad_count = 0usize;
        let mut all_count = 0usize;

        for spec in API_CAPABILITIES {
            assert!(!spec.id.is_empty());
            assert!(!spec.domain.is_empty());
            assert!(!spec.display_name.is_empty());
            assert!(
                seen.insert(spec.id),
                "duplicate capability id in API_CAPABILITIES: {}",
                spec.id
            );
            match spec.audience {
                StudentAudience::UndergraduateOnly => undergrad_count += 1,
                StudentAudience::GraduateOnly => grad_count += 1,
                StudentAudience::AllStudents => all_count += 1,
            }
        }

        assert_eq!(undergrad_count, 7);
        assert_eq!(grad_count, 23);
        assert_eq!(all_count, 19);
        assert_eq!(API_CAPABILITIES.len(), 49);
    }

    #[test]
    fn evaluate_and_check_availability_rules() {
        let undergrad_only = check_api_availability("physical_exam_result", StudentKind::Undergraduate);
        assert!(undergrad_only.available);
        assert_eq!(undergrad_only.reason, None);

        let blocked_for_grad = check_api_availability("physical_exam_result", StudentKind::Graduate);
        assert!(!blocked_for_grad.available);
        assert_eq!(
            blocked_for_grad.reason.as_deref(),
            Some("requires_undergraduate")
        );

        let unknown_undergrad_only =
            check_api_availability("physical_exam_result", StudentKind::Unknown);
        assert!(unknown_undergrad_only.available);
        assert_eq!(
            unknown_undergrad_only.reason.as_deref(),
            Some("student_kind_unknown")
        );

        let grad_only = check_api_availability("graduate_full_plan", StudentKind::Graduate);
        assert!(grad_only.available);
        assert_eq!(grad_only.reason, None);

        let blocked_for_undergrad =
            check_api_availability("graduate_full_plan", StudentKind::Undergraduate);
        assert!(!blocked_for_undergrad.available);
        assert_eq!(
            blocked_for_undergrad.reason.as_deref(),
            Some("requires_graduate")
        );

        let unknown_grad_only = check_api_availability("graduate_full_plan", StudentKind::Unknown);
        assert!(unknown_grad_only.available);
        assert_eq!(
            unknown_grad_only.reason.as_deref(),
            Some("student_kind_unknown")
        );

        let common = check_api_availability("registrar_grades", StudentKind::Unknown);
        assert!(common.available);
        assert_eq!(common.reason, None);

        let unlisted = check_api_availability("some_future_unlisted_api", StudentKind::Undergraduate);
        assert!(unlisted.available);
        assert_eq!(unlisted.audience, StudentAudience::AllStudents);
        assert_eq!(unlisted.reason, None);
    }

    #[test]
    fn list_api_capabilities_filters_by_domain() {
        let all = list_api_capabilities(StudentKind::Graduate, None);
        assert_eq!(all.len(), API_CAPABILITIES.len());

        let thesis = list_api_capabilities(StudentKind::Undergraduate, Some("thesis"));
        assert_eq!(thesis.len(), 2);
        assert!(thesis.iter().all(|item| !item.available));
        assert!(thesis
            .iter()
            .all(|item| item.reason.as_deref() == Some("requires_graduate")));

        let finance = list_api_capabilities(StudentKind::Graduate, Some("FINANCE"));
        assert_eq!(finance.len(), 5);
        assert!(finance.iter().all(|item| item.available));
    }

    #[test]
    fn format_audience_error_exact_format() {
        assert_eq!(
            format_audience_error(
                "physical_exam_result",
                StudentAudience::UndergraduateOnly,
                StudentKind::Graduate
            ),
            "audience_not_supported:physical_exam_result:undergraduate_only:graduate:当前账号为研究生，不支持访问仅限本科生的接口"
        );
        assert_eq!(
            format_audience_error(
                "info_thesis_review_status_json",
                StudentAudience::GraduateOnly,
                StudentKind::Undergraduate
            ),
            "audience_not_supported:info_thesis_review_status_json:graduate_only:undergraduate:当前账号为本科生，不支持访问仅限研究生的接口"
        );
    }
}
