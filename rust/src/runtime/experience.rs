//! Account-scoped presentation choices. No credentials or business records.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct ServiceGlanceDto {
    pub headline: String,
    pub detail: String,
    pub source: String,
    pub status: String,
    pub generated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExperiencePreferencesDto {
    pub compact: bool,
    pub auto_refresh: bool,
    pub preload: bool,
    pub section_order: Vec<String>,
    pub hidden_sections: Vec<String>,
    pub pinned_services: Vec<String>,
    /// The user's dormitory address details. These values are presentation
    /// preferences scoped to the authenticated account, not service records.
    #[serde(default)]
    pub dormitory: Option<DormitoryLocationPreferenceDto>,
    /// A provider-bound default laundry building. A building ID is only
    /// meaningful within the provider that issued it.
    #[serde(default)]
    pub laundry_building: Option<LaundryBuildingPreferenceDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormitoryLocationPreferenceDto {
    pub campus: Option<String>,
    pub building: Option<String>,
    pub floor: Option<String>,
    pub room: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaundryBuildingPreferenceDto {
    pub provider: String,
    pub building_id: String,
}

impl Default for ExperiencePreferencesDto {
    fn default() -> Self {
        Self {
            compact: false,
            auto_refresh: true,
            preload: true,
            section_order: ["schedule", "todos", "services"]
                .map(str::to_owned)
                .to_vec(),
            hidden_sections: Vec::new(),
            pinned_services: [
                "learn",
                "electricity",
                "campus_card",
                "info",
                "classroom",
                "library",
            ]
            .map(str::to_owned)
            .to_vec(),
            dormitory: None,
            laundry_building: None,
        }
    }
}

impl ExperiencePreferencesDto {
    pub(crate) fn validate(&self) -> Result<(), String> {
        const SECTIONS: &[&str] = &["schedule", "todos", "services"];
        const SERVICES: &[&str] = &[
            "learn",
            "registrar",
            "info",
            "library",
            "campus_card",
            "classroom",
            "electricity",
            "usereg",
            "tunet",
            "laundry",
            "thos",
            "sports_availability",
            "sports_my_records",
            "finance_graduate_income",
            "finance_bank_ledger",
            "finance_invoices",
            "academic_program",
            "academic_physical_exam",
            "academic_assessment",
            "academic_course_score",
            "campus_reserves",
            "campus_library_rooms",
            "campus_water",
            "extra_library_traffic",
            "extra_cloud",
            "extra_hall",
            "extra_career",
            "extra_discover",
            "extra_bus",
        ];
        let valid_list = |items: &[String], allowed: &[&str], maximum: usize| {
            items.len() <= maximum
                && items.iter().all(|item| allowed.contains(&item.as_str()))
                && items.iter().collect::<HashSet<_>>().len() == items.len()
        };
        if self.section_order.len() != SECTIONS.len()
            || !valid_list(&self.section_order, SECTIONS, 3)
            || !valid_list(&self.hidden_sections, SECTIONS, 2)
            || !valid_list(&self.pinned_services, SERVICES, SERVICES.len())
            || self.pinned_services.is_empty()
        {
            return Err("首页设置无效，请重新选择".to_owned());
        }
        if let Some(location) = &self.dormitory {
            let values = [
                (&location.campus, 32),
                (&location.building, 48),
                (&location.floor, 16),
                (&location.room, 16),
            ];
            if values
                .iter()
                .any(|(value, maximum)| !valid_optional_text(value.as_deref(), *maximum))
                || (location.building.is_none()
                    && (location.floor.is_some() || location.room.is_some()))
                || values.iter().all(|(value, _)| value.is_none())
            {
                return Err("宿舍位置无效，请重新填写".to_owned());
            }
        }
        if let Some(laundry) = &self.laundry_building {
            if !["jieli", "haile", "xiaolan"].contains(&laundry.provider.as_str())
                || laundry.building_id.is_empty()
                || laundry.building_id.len() > 64
                || !laundry
                    .building_id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            {
                return Err("洗衣楼栋无效，请重新选择".to_owned());
            }
        }
        Ok(())
    }
}

fn valid_optional_text(value: Option<&str>, maximum: usize) -> bool {
    value.is_none_or(|text| {
        !text.is_empty()
            && text.trim() == text
            && text.chars().count() <= maximum
            && !text.chars().any(char::is_control)
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExperiencePreferencesPayload {
    pub account_scope: String,
    pub preferences: ExperiencePreferencesDto,
}

#[cfg(test)]
mod tests {
    use super::ExperiencePreferencesDto;

    #[test]
    fn default_preferences_are_valid() {
        assert!(ExperiencePreferencesDto::default().validate().is_ok());
    }

    #[test]
    fn peer_campus_service_ids_are_accepted() {
        let mut prefs = ExperiencePreferencesDto::default();
        prefs.pinned_services = [
            "laundry",
            "sports_availability",
            "finance_invoices",
            "extra_hall",
            "academic_program",
        ]
        .map(str::to_owned)
        .to_vec();
        assert!(prefs.validate().is_ok());
    }

    #[test]
    fn more_than_six_unique_valid_services_are_accepted() {
        let mut prefs = ExperiencePreferencesDto::default();
        prefs.pinned_services = [
            "learn",
            "registrar",
            "info",
            "library",
            "campus_card",
            "classroom",
            "electricity",
            "usereg",
            "tunet",
            "laundry",
            "thos",
            "sports_availability",
            "sports_my_records",
            "finance_graduate_income",
            "finance_bank_ledger",
            "finance_invoices",
            "academic_program",
            "academic_physical_exam",
            "academic_assessment",
            "academic_course_score",
            "campus_reserves",
            "campus_library_rooms",
            "campus_water",
            "extra_library_traffic",
            "extra_cloud",
            "extra_hall",
            "extra_career",
            "extra_discover",
            "extra_bus",
        ]
        .map(str::to_owned)
        .to_vec();
        assert_eq!(prefs.pinned_services.len(), 29);
        assert!(prefs.validate().is_ok());
    }

    #[test]
    fn duplicate_unknown_and_empty_pinned_services_are_rejected() {
        let mut duplicate = ExperiencePreferencesDto::default();
        duplicate.pinned_services = ["learn", "laundry", "learn"]
            .map(str::to_owned)
            .to_vec();
        assert!(duplicate.validate().is_err());

        let mut unknown = ExperiencePreferencesDto::default();
        unknown.pinned_services = ["learn", "nonexistent_service"]
            .map(str::to_owned)
            .to_vec();
        assert!(unknown.validate().is_err());

        let mut empty = ExperiencePreferencesDto::default();
        empty.pinned_services.clear();
        assert!(empty.validate().is_err());
    }
}
