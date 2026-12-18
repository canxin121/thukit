//! Local calendar editing and verified Learn course associations.
use super::{
    campus::{CampusScheduleDto, CampusSemesterScheduleDto},
    runtime::LearnCourseDto,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScheduleWorkspaceDto {
    pub schedule: CampusSemesterScheduleDto,
    pub courses: Vec<LearnCourseDto>,
    pub links: Vec<ScheduleCourseLinkDto>,
    pub removed_events: Vec<CampusScheduleDto>,
    pub conflict_ids: Vec<String>,
    pub course_error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScheduleCourseLinkDto {
    pub event_id: String,
    pub course_id: Option<String>,
    /// auto_code, auto_title, manual, unmatched, ambiguous, detached.
    pub method: String,
    pub candidate_ids: Vec<String>,
    pub locally_edited: bool,
    pub series_count: u32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScheduleEditDto {
    #[serde(default, alias = "eventId")]
    pub event_id: Option<String>,
    /// single or series. Series retains the existing teaching weeks.
    pub scope: String,
    pub title: String,
    /// RFC3339 with an explicit offset; the backend uses campus time.
    #[serde(alias = "startsAt")]
    pub starts_at: String,
    #[serde(alias = "endsAt")]
    pub ends_at: String,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// For a new recurring class; empty means only the selected date.
    #[serde(default, alias = "repeatWeeks")]
    pub repeat_weeks: Vec<u32>,
    /// A verified Learn course selection for a newly added class.
    #[serde(default, alias = "courseId")]
    pub course_id: Option<String>,
}
