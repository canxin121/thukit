//! Read-only parsers, masking helpers, and avatar validation for INFO portal
//! identity enrichment (`icCardPicture` and `id.tsinghua.edu.cn` account
//! settings).

use std::fmt;

use base64::Engine as _;
use scraper::{Html, Selector};

use crate::info_session::InfoSessionError;
use crate::protocol::AcademicStage;

/// Maximum accepted raw avatar image size (512 KiB).
pub const MAX_IC_CARD_AVATAR_BYTES: usize = 512 * 1024;

/// INFO portal roaming path for the user's campus card portrait image.
pub const IC_CARD_PICTURE_PATH: &str = "/f/info/gxfw_fg/common/cardRoaming/icCardPicture";

/// Account settings page on `id.tsinghua.edu.cn` reachable directly or after an
/// `AUTHWEB` roaming hop from INFO.
pub const AUTHWEB_ACCOUNT_SETTINGS_PATH: &str = "/f/account/settings";

/// INFO portal `AUTHWEB` roaming endpoint used by `headeractive.js`.
pub const AUTHWEB_ROAMING_PATH: &str = "/f/info/portal_fg/teacher/roamingToApp";

/// Sensitive keys that must never leak through `InfoUserProfile::raw_fields`.
const SENSITIVE_RAW_PROFILE_KEYS: &[&str] = &[
    "zjhm",
    "zjlxm",
    "sfzh",
    "idcard",
    "csrq",
    "txdz",
    "yddh",
    "yddh2",
    "lxdh",
    "lxdh2",
    "sjh",
    "dh",
    "phone",
    "mobile",
    "password",
    "passwd",
];

/// Returns true if a `grjbxx` field key carries sensitive personal identifiers
/// (government ID or unmasked phone numbers) that should be withheld from
/// `raw_fields`.
pub fn is_sensitive_raw_profile_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    SENSITIVE_RAW_PROFILE_KEYS.iter().any(|k| *k == lower)
}

/// Masks a phone number so no unmasked phone number leaks into Flutter DTOs or
/// diagnostics (e.g. `13181185338` -> `131****5338`).
pub fn mask_phone_number(phone: &str) -> String {
    let trimmed = phone.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() >= 7 {
        let prefix: String = chars[..3].iter().collect();
        let suffix: String = chars[chars.len() - 4..].iter().collect();
        format!("{prefix}****{suffix}")
    } else if chars.len() >= 4 {
        let prefix: String = chars[..1].iter().collect();
        let suffix: String = chars[chars.len() - 2..].iter().collect();
        format!("{prefix}***{suffix}")
    } else {
        "****".to_owned()
    }
}

/// Infers a canonical `"undergraduate"` / `"graduate"` / `"faculty"` label from
/// an authoritative student/staff ID and optional Chinese role description.
pub fn infer_academic_stage_label(
    user_id: &str,
    identity_type: Option<&str>,
) -> Option<String> {
    if let Some(role) = identity_type.map(str::trim).filter(|s| !s.is_empty()) {
        if role.contains("硕士") || role.contains("博士") || role.contains("研究生") {
            return Some("graduate".to_owned());
        }
        if role.contains("本科") {
            return Some("undergraduate".to_owned());
        }
        if role.contains("教工") || role.contains("教师") || role.contains("职工") {
            return Some("faculty".to_owned());
        }
    }
    let trimmed = user_id.trim();
    if trimmed.len() == 10 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        match &trimmed[4..6] {
            "01" | "00" | "02" | "03" => return Some("undergraduate".to_owned()),
            "20" | "21" | "22" | "30" | "31" | "32" => return Some("graduate".to_owned()),
            _ => {}
        }
    }
    None
}

/// Parses a canonical `"undergraduate"` / `"graduate"` label back into
/// [`AcademicStage`].
pub fn academic_stage_from_label(label: &str) -> Option<AcademicStage> {
    match label.trim().to_ascii_lowercase().as_str() {
        "undergraduate" => Some(AcademicStage::Undergraduate),
        "graduate" => Some(AcademicStage::Graduate),
        _ => None,
    }
}

/// Validated campus card portrait image downloaded from INFO's `icCardPicture`
/// roaming endpoint.
#[derive(Clone, PartialEq, Eq)]
pub struct IcCardAvatar {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub base64: String,
}

impl fmt::Debug for IcCardAvatar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IcCardAvatar")
            .field("content_type", &self.content_type)
            .field("byte_len", &self.bytes.len())
            .finish()
    }
}

impl IcCardAvatar {
    /// Validates image bytes and MIME type and produces a base64 payload safe
    /// for Flutter `Image.memory` rendering.
    pub fn from_bytes(bytes: Vec<u8>, content_type: Option<&str>) -> Result<Self, InfoSessionError> {
        if bytes.is_empty() || bytes.len() > MAX_IC_CARD_AVATAR_BYTES {
            return Err(InfoSessionError::PortalAccountResponse);
        }
        let normalized_ct = content_type
            .and_then(|raw| raw.split(';').next())
            .map(str::trim)
            .filter(|ct| !ct.is_empty())
            .map(str::to_ascii_lowercase);
        let detected_ct = detect_image_magic(&bytes);
        let final_ct = match (normalized_ct.as_deref(), detected_ct) {
            (Some(ct), _) if ct.starts_with("image/") => ct.to_owned(),
            (_, Some(magic_ct)) => magic_ct.to_owned(),
            _ => return Err(InfoSessionError::PortalAccountResponse),
        };
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        Ok(Self {
            bytes,
            content_type: final_ct,
            base64: encoded,
        })
    }
}

fn detect_image_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("image/jpeg");
    }
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some("image/png");
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

/// Account metadata parsed from `https://id.tsinghua.edu.cn/f/account/settings`.
///
/// `raw_phone` is kept strictly inside the Rust runtime for optional internal
/// reuse (e.g. sports booking phone prefill) and is redacted from `Debug`.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct AuthWebAccountProfile {
    pub user_id: Option<String>,
    pub name: Option<String>,
    pub username: Option<String>,
    pub unit_name: Option<String>,
    pub masked_phone: Option<String>,
    pub raw_phone: Option<String>,
}

impl fmt::Debug for AuthWebAccountProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthWebAccountProfile")
            .field("user_id", &self.user_id)
            .field("name", &self.name)
            .field("username", &self.username)
            .field("unit_name", &self.unit_name)
            .field("masked_phone", &self.masked_phone)
            .field("has_raw_phone", &self.raw_phone.is_some())
            .finish()
    }
}

/// Parses `https://id.tsinghua.edu.cn/f/account/settings` HTML into an
/// [`AuthWebAccountProfile`].
pub fn parse_authweb_account_settings_html(
    html: &str,
) -> Result<AuthWebAccountProfile, InfoSessionError> {
    if html.trim().is_empty() || html.len() > 2 * 1024 * 1024 {
        return Err(InfoSessionError::PortalAccountResponse);
    }
    if html.contains("请选择你的身份")
        || html.contains("已有账号")
        || html.contains("欢迎使用清华大学用户电子身份服务系统")
        || (html.contains("i_user") && html.contains("i_pass"))
    {
        return Err(InfoSessionError::LoginRequired);
    }

    let document = Html::parse_document(html);
    let label_selector =
        Selector::parse("label, th, dt, span").expect("valid label selector");
    let mut profile = AuthWebAccountProfile::default();

    for label in document.select(&label_selector) {
        let key = normalize_text(&label.text().collect::<String>());
        if !matches!(
            key.as_str(),
            "证件号" | "学号" | "工号" | "姓名" | "用户名" | "单位" | "院系" | "手机号"
        ) {
            continue;
        }
        let Some(value) = extract_associated_field_value(&label) else {
            continue;
        };
        if value.is_empty() {
            continue;
        }
        match key.as_str() {
            "证件号" | "学号" | "工号" if profile.user_id.is_none() => {
                profile.user_id = Some(value);
            }
            "姓名" if profile.name.is_none() => {
                profile.name = Some(value);
            }
            "用户名" if profile.username.is_none() => {
                profile.username = Some(value);
            }
            "单位" | "院系" if profile.unit_name.is_none() => {
                profile.unit_name = Some(value);
            }
            "手机号" if profile.raw_phone.is_none() => {
                let masked = mask_phone_number(&value);
                if !masked.is_empty() {
                    profile.masked_phone = Some(masked);
                }
                profile.raw_phone = Some(value);
            }
            _ => {}
        }
    }

    if profile.user_id.is_none() && profile.username.is_none() && profile.name.is_none() {
        return Err(InfoSessionError::PortalAccountResponse);
    }

    Ok(profile)
}

fn extract_associated_field_value(label: &scraper::ElementRef<'_>) -> Option<String> {
    // Pattern 1: <label>姓名</label><div ...><p>张旭东</p></div> or sibling <p>
    let mut sibling = label.next_sibling();
    while let Some(node) = sibling {
        if let Some(el) = scraper::ElementRef::wrap(node) {
            let text = normalize_text(&el.text().collect::<String>());
            if !text.is_empty() {
                return Some(text);
            }
        }
        sibling = node.next_sibling();
    }
    // Pattern 2: <div class="form-group">...<label>...</label>...<p class="form-control-static">...</p></div>
    if let Some(parent) = label.parent().and_then(scraper::ElementRef::wrap) {
        let p_sel = Selector::parse("p, .form-control-static, span").ok()?;
        for cand in parent.select(&p_sel) {
            let text = normalize_text(&cand.text().collect::<String>());
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn normalize_text(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == ':' || c == '：')
        .trim()
        .to_owned()
}
