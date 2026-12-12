use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::{
    CampusOverview, Course, DateRange, NewTodo, ScheduleItem, TodoFilter, TodoItem, TodoStatus,
};
use crate::error::ServiceError;

/// Per-section status returned by adapters that can provide a partial campus
/// response. Values are stable categories for the application boundary; raw
/// protocol errors stay inside Rust.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusOverviewSectionErrors {
    pub courses: Option<String>,
    pub schedule: Option<String>,
    pub todos: Option<String>,
    pub services: Option<String>,
    pub updates: Option<String>,
}

impl CampusOverviewSectionErrors {
    pub fn is_empty(&self) -> bool {
        self.courses.is_none()
            && self.schedule.is_none()
            && self.todos.is_none()
            && self.services.is_none()
            && self.updates.is_none()
    }
}

/// A domain overview plus independent section failures. A source can return
/// usable course data even when assignments are unavailable, while callers can
/// still render an explicit todo error instead of mistaking it for an empty
/// list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampusOverviewSections {
    pub overview: CampusOverview,
    pub errors: CampusOverviewSectionErrors,
    /// Typed recovery evidence retained inside Rust.  It is deliberately not
    /// part of the bridge DTO: a section's user-facing error remains stable,
    /// while the runtime can distinguish an explicit authentication expiry
    /// from a transport, parser, or business failure before deciding whether
    /// one bounded service refresh is allowed.
    #[serde(skip)]
    pub(crate) recovery: CampusOverviewRecoveryHints,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CampusOverviewRecoveryHints {
    pub learn_session_expired: bool,
    pub registrar_session_expired: bool,
}

impl CampusOverviewRecoveryHints {
    pub(crate) const fn is_empty(self) -> bool {
        !self.learn_session_expired && !self.registrar_session_expired
    }
}

#[async_trait]
pub trait CampusDataSource: Send + Sync {
    async fn list_courses(&self) -> Result<Vec<Course>, ServiceError>;

    async fn list_schedule(&self, range: DateRange) -> Result<Vec<ScheduleItem>, ServiceError>;

    async fn list_todos(&self, filter: TodoFilter) -> Result<Vec<TodoItem>, ServiceError>;

    async fn campus_overview(&self, date: NaiveDate) -> Result<CampusOverview, ServiceError>;

    async fn campus_overview_sections(
        &self,
        date: NaiveDate,
    ) -> Result<CampusOverviewSections, ServiceError> {
        self.campus_overview(date)
            .await
            .map(|overview| CampusOverviewSections {
                overview,
                errors: CampusOverviewSectionErrors::default(),
                recovery: CampusOverviewRecoveryHints::default(),
            })
    }

    async fn create_todo(&self, input: NewTodo) -> Result<TodoItem, ServiceError>;

    async fn set_todo_status(&self, id: Uuid, status: TodoStatus)
    -> Result<TodoItem, ServiceError>;
}

pub type DynCampusDataSource = Arc<dyn CampusDataSource>;

/// Data held by the test-only campus fixture source.
///
/// This type remains public for compatibility with the old replaceable-source
/// API, but it is not a production cache or persistence model.  Production
/// builds reject every operation on [`FixtureCampusService`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FixtureCampusData {
    pub semester: Option<String>,
    pub courses: Vec<Course>,
    pub schedule: Vec<ScheduleItem>,
    pub todos: Vec<TodoItem>,
}

/// Compatibility name for callers that still import the old fixture payload.
#[doc(hidden)]
pub type InMemoryData = FixtureCampusData;

/// An inert compatibility source retained for legacy Rust callers.
///
/// The production library keeps the type available so the legacy Rust API can
/// compile, but all reads, snapshots, overviews, and todo writes return an
/// adapter error there.  This prevents a demo source from becoming a macOS
/// runtime data source through a public trait object or bridge call.
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
#[derive(Debug, Clone)]
pub struct FixtureCampusService {
    state: Arc<RwLock<FixtureCampusData>>,
}

/// Compatibility name for the old public source type.  New code should use
/// [`FixtureCampusService`] so the fixture-only boundary is visible at the
/// call site.
#[doc(hidden)]
pub type InMemoryCampusService = FixtureCampusService;

impl FixtureCampusService {
    pub fn new(data: FixtureCampusData) -> Self {
        Self {
            state: Arc::new(RwLock::new(data)),
        }
    }

    pub fn empty() -> Self {
        Self::new(FixtureCampusData::default())
    }

    /// Creates an inert compatibility source.
    pub fn fixture() -> Self {
        Self::fixture_on(Utc::now().date_naive())
    }

    /// Creates an inert compatibility source; no synthetic records are loaded.
    pub fn fixture_on(date: NaiveDate) -> Self {
        let _ = date;
        Self::empty()
    }

    /// Legacy bridge compatibility constructor; the source is inert.
    pub fn demo() -> Self {
        Self::fixture()
    }

    /// Legacy bridge compatibility constructor; the source is inert.
    pub fn demo_on(date: NaiveDate) -> Self {
        Self::fixture_on(date)
    }

    pub fn snapshot(&self) -> Result<FixtureCampusData, ServiceError> {
        ensure_fixture_build()?;
        Ok(self.state.read()?.clone())
    }
}

#[async_trait]
impl CampusDataSource for FixtureCampusService {
    async fn list_courses(&self) -> Result<Vec<Course>, ServiceError> {
        ensure_fixture_build()?;
        let mut courses = self.state.read()?.courses.to_vec();
        courses.sort_by(|left, right| left.code.cmp(&right.code));
        Ok(courses)
    }

    async fn list_schedule(&self, range: DateRange) -> Result<Vec<ScheduleItem>, ServiceError> {
        ensure_fixture_build()?;
        let mut schedule = self
            .state
            .read()?
            .schedule
            .iter()
            .filter(|item| range.overlaps(item.starts_at, item.ends_at))
            .cloned()
            .collect::<Vec<_>>();
        schedule.sort_by_key(|item| item.starts_at);
        Ok(schedule)
    }

    async fn list_todos(&self, filter: TodoFilter) -> Result<Vec<TodoItem>, ServiceError> {
        ensure_fixture_build()?;
        let mut todos = self
            .state
            .read()?
            .todos
            .iter()
            .filter(|todo| filter.include_completed || !todo.status.is_closed())
            .filter(|todo| {
                filter
                    .course_id
                    .is_none_or(|course_id| todo.course_id == Some(course_id))
            })
            .filter(|todo| {
                filter
                    .due_before
                    .is_none_or(|due_before| todo.due_at.is_some_and(|due_at| due_at < due_before))
            })
            .cloned()
            .collect::<Vec<_>>();
        sort_todos(&mut todos);
        Ok(todos)
    }

    async fn campus_overview(&self, date: NaiveDate) -> Result<CampusOverview, ServiceError> {
        ensure_fixture_build()?;
        let range = DateRange::for_date(date)?;
        let data = self.snapshot()?;

        let mut today_schedule = data
            .schedule
            .iter()
            .filter(|item| range.overlaps(item.starts_at, item.ends_at))
            .cloned()
            .collect::<Vec<_>>();
        today_schedule.sort_by_key(|item| item.starts_at);

        let pending_todo_count = data
            .todos
            .iter()
            .filter(|todo| !todo.status.is_closed())
            .count();
        let completed_todo_count = data
            .todos
            .iter()
            .filter(|todo| todo.status.is_closed())
            .count();

        let mut upcoming_todos = data
            .todos
            .iter()
            .filter(|todo| !todo.status.is_closed())
            .cloned()
            .collect::<Vec<_>>();
        sort_todos(&mut upcoming_todos);

        let next_schedule = data
            .schedule
            .iter()
            .filter(|item| item.starts_at >= range.start)
            .min_by(|left, right| left.starts_at.cmp(&right.starts_at))
            .cloned();

        Ok(CampusOverview {
            date,
            generated_at: Utc::now(),
            semester: data.semester,
            course_count: count_as_u32(data.courses.len()),
            pending_todo_count: count_as_u32(pending_todo_count),
            completed_todo_count: count_as_u32(completed_todo_count),
            today_schedule,
            upcoming_todos,
            next_schedule,
        })
    }

    async fn create_todo(&self, input: NewTodo) -> Result<TodoItem, ServiceError> {
        ensure_fixture_build()?;
        input.validate()?;
        let now = Utc::now();
        let todo = TodoItem {
            id: Uuid::new_v4(),
            title: input.title.trim().to_owned(),
            description: input.description,
            status: TodoStatus::Pending,
            priority: input.priority,
            due_at: input.due_at,
            course_id: input.course_id,
            created_at: now,
            updated_at: now,
        };

        self.state.write()?.todos.push(todo.clone());
        Ok(todo)
    }

    async fn set_todo_status(
        &self,
        id: Uuid,
        status: TodoStatus,
    ) -> Result<TodoItem, ServiceError> {
        ensure_fixture_build()?;
        let mut state = self.state.write()?;
        let todo = state
            .todos
            .iter_mut()
            .find(|todo| todo.id == id)
            .ok_or(ServiceError::NotFound { entity: "todo", id })?;
        todo.status = status;
        todo.updated_at = Utc::now();
        Ok(todo.clone())
    }
}

fn ensure_fixture_build() -> Result<(), ServiceError> {
    Err(ServiceError::Adapter {
        message: "in-memory campus fixture is available only in Rust tests".to_owned(),
    })
}

fn sort_todos(todos: &mut [TodoItem]) {
    todos.sort_by(|left, right| {
        left.status
            .is_closed()
            .cmp(&right.status.is_closed())
            .then_with(|| right.priority.rank().cmp(&left.priority.rank()))
            .then_with(|| compare_optional_dates(left.due_at, right.due_at))
            .then_with(|| left.created_at.cmp(&right.created_at))
    });
}

fn compare_optional_dates(
    left: Option<DateTime<Utc>>,
    right: Option<DateTime<Utc>>,
) -> std::cmp::Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn count_as_u32(value: usize) -> u32 {
    value.try_into().unwrap_or(u32::MAX)
}
