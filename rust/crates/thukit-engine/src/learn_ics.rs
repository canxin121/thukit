//! RFC 5545 `.ics` (iCalendar) exporter for Tsinghua campus deadlines, todos,
//! schedules, and examinations.
//!
//! This module provides a domain-agnostic [`IcsCalendar`] / [`IcsEvent`]
//! builder alongside direct converters from [`LearnHomeworkRecord`],
//! [`TodoItem`], [`ScheduleItem`], and [`RegistrarExamRecord`].
//!
//! Output adheres to RFC 5545:
//! - CRLF (`\r\n`) line endings throughout.
//! - Content lines folded at 75 octets on UTF-8 character boundaries using
//!   `\r\n ` continuation lines.
//! - Proper `TEXT` property escaping for `\`, `;`, `,`, and newlines (`\n`).
//! - Support for UTC (`YYYYMMDDTHHMMSSZ`), zoned (`TZID=...:YYYYMMDDTHHMMSS`),
//!   and all-day (`VALUE=DATE:YYYYMMDD`) date-time values.
//! - Optional `VALARM` display reminders with negative ISO-8601 duration triggers.

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::domain::{ScheduleItem, ScheduleKind, TodoItem, TodoStatus};
use crate::learn_todos::{HomeworkBucket, LearnHomeworkRecord};
use crate::registrar_client::registrar_exam::{RegistrarExamRecord, RegistrarExamSession};

/// RFC 5545 `VERSION` value.
pub const ICS_VERSION: &str = "2.0";

/// RFC 5545 `PRODID` identifying THUKit-generated calendars.
pub const ICS_PRODID: &str = "-//THUKit//Tsinghua Calendar//EN";

/// RFC 5545 `CALSCALE` value.
pub const ICS_CALSCALE: &str = "GREGORIAN";

/// Default IANA timezone identifier for Tsinghua campus events.
pub const DEFAULT_TIMEZONE_ID: &str = "Asia/Shanghai";

/// Maximum physical line length in octets before folding (RFC 5545 §3.1).
const MAX_LINE_OCTETS: usize = 75;

/// Beijing Standard Time (`UTC+08:00`) offset in seconds.
const BEIJING_OFFSET_SECONDS: i32 = 8 * 60 * 60;

/// Errors raised while constructing or converting `.ics` calendar events.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum IcsError {
    #[error("event UID must not be empty")]
    EmptyUid,

    #[error("event summary must not be empty")]
    EmptySummary,

    #[error("event end time precedes start time")]
    EndBeforeStart,

    #[error("record does not have a due date or scheduled timestamp")]
    MissingTimestamp,

    #[error("invalid examination date for year {year}: {month:02}.{day:02}")]
    InvalidExamDate { year: i32, month: u8, day: u8 },

    #[error("alarm trigger minutes must be greater than zero")]
    InvalidAlarmMinutes,
}

/// Date or date-time value formatted according to RFC 5545 §3.3.4 / §3.3.5.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IcsDateTime {
    /// UTC timestamp formatted as `YYYYMMDDTHHMMSSZ`.
    Utc(DateTime<Utc>),
    /// Local wall-clock timestamp paired with an IANA `TZID` parameter,
    /// formatted as `;TZID=<tzid>:YYYYMMDDTHHMMSS`.
    Zoned {
        tzid: String,
        datetime: NaiveDateTime,
    },
    /// Whole-day date formatted as `;VALUE=DATE:YYYYMMDD`.
    AllDay(NaiveDate),
}

impl IcsDateTime {
    /// Creates a UTC timestamp value.
    pub fn utc(datetime: DateTime<Utc>) -> Self {
        Self::Utc(datetime)
    }

    /// Creates a Beijing (`Asia/Shanghai`) zoned timestamp from a naive wall-clock time.
    pub fn beijing(datetime: NaiveDateTime) -> Self {
        Self::Zoned {
            tzid: DEFAULT_TIMEZONE_ID.to_owned(),
            datetime,
        }
    }

    /// Creates an all-day date value.
    pub fn all_day(date: NaiveDate) -> Self {
        Self::AllDay(date)
    }

    /// Formats a property line such as `DTSTART:...` or `DTEND;TZID=...:...`.
    fn format_property(&self, property_name: &str) -> String {
        match self {
            Self::Utc(dt) => format!("{property_name}:{}", dt.format("%Y%m%dT%H%M%SZ")),
            Self::Zoned { tzid, datetime } => {
                format!(
                    "{property_name};TZID={}:{}",
                    sanitize_param_value(tzid),
                    datetime.format("%Y%m%dT%H%M%S")
                )
            }
            Self::AllDay(date) => format!("{property_name};VALUE=DATE:{}", date.format("%Y%m%d")),
        }
    }

    /// Compares two timestamps when they share the same representation.
    fn precedes(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Utc(a), Self::Utc(b)) => a < b,
            (
                Self::Zoned {
                    tzid: ta,
                    datetime: da,
                },
                Self::Zoned {
                    tzid: tb,
                    datetime: db,
                },
            ) if ta == tb => da < db,
            (Self::AllDay(a), Self::AllDay(b)) => a < b,
            _ => false,
        }
    }
}

/// RFC 5545 `STATUS` property values for `VEVENT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IcsStatus {
    Tentative,
    Confirmed,
    Cancelled,
}

impl IcsStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tentative => "TENTATIVE",
            Self::Confirmed => "CONFIRMED",
            Self::Cancelled => "CANCELLED",
        }
    }
}

/// An RFC 5545 `VALARM` display reminder triggered before `DTSTART`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcsAlarm {
    /// Positive number of minutes before `DTSTART` when the alarm fires.
    pub minutes_before: u32,
    /// Display message shown by calendar clients.
    pub description: String,
}

impl IcsAlarm {
    /// Creates a new display reminder firing `minutes_before` minutes before the event.
    pub fn display(
        minutes_before: u32,
        description: impl Into<String>,
    ) -> Result<Self, IcsError> {
        if minutes_before == 0 {
            return Err(IcsError::InvalidAlarmMinutes);
        }
        let description = description.into();
        Ok(Self {
            minutes_before,
            description: if description.trim().is_empty() {
                "Reminder".to_owned()
            } else {
                description
            },
        })
    }

    /// Formats the RFC 5545 `TRIGGER` duration (e.g. `-PT30M`, `-PT1H`, `-P1D`).
    pub fn trigger_duration(&self) -> String {
        let mins = self.minutes_before;
        if mins % (24 * 60) == 0 {
            format!("-P{}D", mins / (24 * 60))
        } else if mins % 60 == 0 {
            format!("-PT{}H", mins / 60)
        } else {
            format!("-PT{mins}M")
        }
    }
}

/// A single RFC 5545 `VEVENT` component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcsEvent {
    pub uid: String,
    pub dtstamp: DateTime<Utc>,
    pub dtstart: IcsDateTime,
    pub dtend: Option<IcsDateTime>,
    pub summary: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub categories: Vec<String>,
    pub status: Option<IcsStatus>,
    pub alarms: Vec<IcsAlarm>,
}

/// Fluent builder for constructing validated [`IcsEvent`] instances.
#[derive(Debug, Clone)]
pub struct IcsEventBuilder {
    uid: String,
    dtstamp: DateTime<Utc>,
    dtstart: IcsDateTime,
    dtend: Option<IcsDateTime>,
    summary: String,
    description: Option<String>,
    location: Option<String>,
    categories: Vec<String>,
    status: Option<IcsStatus>,
    alarms: Vec<IcsAlarm>,
}

impl IcsEventBuilder {
    /// Starts a new event builder with required `UID`, `SUMMARY`, and `DTSTART`.
    pub fn new(
        uid: impl Into<String>,
        summary: impl Into<String>,
        dtstart: IcsDateTime,
    ) -> Self {
        Self {
            uid: uid.into(),
            dtstamp: Utc::now(),
            dtstart,
            dtend: None,
            summary: summary.into(),
            description: None,
            location: None,
            categories: Vec::new(),
            status: None,
            alarms: Vec::new(),
        }
    }

    pub fn dtstamp(mut self, dtstamp: DateTime<Utc>) -> Self {
        self.dtstamp = dtstamp;
        self
    }

    pub fn dtend(mut self, dtend: IcsDateTime) -> Self {
        self.dtend = Some(dtend);
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        let text = description.into();
        if !text.trim().is_empty() {
            self.description = Some(text);
        }
        self
    }

    pub fn location(mut self, location: impl Into<String>) -> Self {
        let text = location.into();
        if !text.trim().is_empty() {
            self.location = Some(text);
        }
        self
    }

    pub fn category(mut self, category: impl Into<String>) -> Self {
        let text = category.into();
        if !text.trim().is_empty() {
            self.categories.push(text);
        }
        self
    }

    pub fn status(mut self, status: IcsStatus) -> Self {
        self.status = Some(status);
        self
    }

    pub fn alarm(mut self, alarm: IcsAlarm) -> Self {
        self.alarms.push(alarm);
        self
    }

    /// Validates and builds the [`IcsEvent`].
    pub fn build(self) -> Result<IcsEvent, IcsError> {
        let uid = self.uid.trim().to_owned();
        if uid.is_empty() {
            return Err(IcsError::EmptyUid);
        }
        let summary = self.summary.trim().to_owned();
        if summary.is_empty() {
            return Err(IcsError::EmptySummary);
        }
        if let Some(ref dtend) = self.dtend {
            if dtend.precedes(&self.dtstart) {
                return Err(IcsError::EndBeforeStart);
            }
        }
        Ok(IcsEvent {
            uid,
            dtstamp: self.dtstamp,
            dtstart: self.dtstart,
            dtend: self.dtend,
            summary,
            description: self.description,
            location: self.location,
            categories: self.categories,
            status: self.status,
            alarms: self.alarms,
        })
    }
}

impl IcsEvent {
    /// Starts a fluent [`IcsEventBuilder`].
    pub fn builder(
        uid: impl Into<String>,
        summary: impl Into<String>,
        dtstart: IcsDateTime,
    ) -> IcsEventBuilder {
        IcsEventBuilder::new(uid, summary, dtstart)
    }

    /// Converts a Web Learning [`LearnHomeworkRecord`] into a deadline `VEVENT`.
    ///
    /// Uses `due_at` (falling back to `late_due_at`) as the deadline timestamp
    /// with a 30-minute display block ending at the deadline and a 60-minute
    /// advance reminder for pending assignments.
    pub fn from_learn_homework(
        record: &LearnHomeworkRecord,
        course_name: Option<&str>,
        dtstamp: DateTime<Utc>,
    ) -> Result<Self, IcsError> {
        let due_at = record
            .due_at
            .or(record.late_due_at)
            .ok_or(IcsError::MissingTimestamp)?;
        let title = record
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled Homework");

        let summary = match course_name.map(str::trim).filter(|s| !s.is_empty()) {
            Some(course) => format!("[{course}] {title}"),
            None => title.to_owned(),
        };

        let id_part = record
            .student_id
            .as_deref()
            .or(record.base_id.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown");
        let uid = format!("learn-hw-{id_part}@thukit.tsinghua.edu.cn");

        let mut desc_lines = Vec::new();
        if let Some(course) = course_name.map(str::trim).filter(|s| !s.is_empty()) {
            desc_lines.push(format!("Course: {course}"));
        }
        desc_lines.push(format!("Status: {}", homework_bucket_label(record.bucket)));
        if let Some(late_due) = record.late_due_at {
            if record.due_at.is_some() {
                desc_lines.push(format!(
                    "Late deadline: {}",
                    format_beijing_human(late_due)
                ));
            }
        }
        if let Some(submitted) = record.submitted_at {
            desc_lines.push(format!("Submitted: {}", format_beijing_human(submitted)));
        }

        let start = due_at - Duration::minutes(30);
        let mut builder = IcsEventBuilder::new(uid, summary.clone(), IcsDateTime::utc(start))
            .dtstamp(dtstamp)
            .dtend(IcsDateTime::utc(due_at))
            .description(desc_lines.join("\n"))
            .category("Homework")
            .status(IcsStatus::Confirmed);

        if record.bucket == HomeworkBucket::Pending {
            builder = builder.alarm(IcsAlarm::display(60, format!("Due soon: {summary}"))?);
        }

        builder.build()
    }

    /// Converts a campus [`TodoItem`] into a deadline `VEVENT`.
    pub fn from_todo_item(todo: &TodoItem, dtstamp: DateTime<Utc>) -> Result<Self, IcsError> {
        let due_at = todo.due_at.ok_or(IcsError::MissingTimestamp)?;
        let uid = format!("todo-{}@thukit.tsinghua.edu.cn", todo.id);
        let start = due_at - Duration::minutes(30);

        let status = match todo.status {
            TodoStatus::Archived => IcsStatus::Cancelled,
            TodoStatus::Pending | TodoStatus::InProgress | TodoStatus::Completed => {
                IcsStatus::Confirmed
            }
        };

        let mut builder = IcsEventBuilder::new(uid, todo.title.clone(), IcsDateTime::utc(start))
            .dtstamp(dtstamp)
            .dtend(IcsDateTime::utc(due_at))
            .category("Todo")
            .status(status);

        if let Some(ref desc) = todo.description {
            builder = builder.description(desc.clone());
        }
        if matches!(todo.status, TodoStatus::Pending | TodoStatus::InProgress) {
            builder = builder.alarm(IcsAlarm::display(
                30,
                format!("Todo due: {}", todo.title),
            )?);
        }

        builder.build()
    }

    /// Converts a campus [`ScheduleItem`] into a `VEVENT`.
    pub fn from_schedule_item(item: &ScheduleItem, dtstamp: DateTime<Utc>) -> Result<Self, IcsError> {
        let uid = format!("schedule-{}@thukit.tsinghua.edu.cn", item.id);
        let (dtstart, dtend) = if item.all_day {
            let start_date = item.starts_at.date_naive();
            let end_date = item
                .ends_at
                .map(|dt| dt.date_naive())
                .filter(|d| *d > start_date)
                .unwrap_or_else(|| start_date + Duration::days(1));
            (IcsDateTime::all_day(start_date), IcsDateTime::all_day(end_date))
        } else {
            let end = item
                .ends_at
                .filter(|end| *end >= item.starts_at)
                .unwrap_or_else(|| item.starts_at + Duration::hours(1));
            (IcsDateTime::utc(item.starts_at), IcsDateTime::utc(end))
        };

        let category = match item.kind {
            ScheduleKind::Course => "Course",
            ScheduleKind::Exam => "Exam",
            ScheduleKind::Event => "Event",
            ScheduleKind::Deadline => "Deadline",
            ScheduleKind::Reminder => "Reminder",
        };

        let mut builder = IcsEventBuilder::new(uid, item.title.clone(), dtstart)
            .dtstamp(dtstamp)
            .dtend(dtend)
            .category(category)
            .status(IcsStatus::Confirmed);

        if let Some(ref loc) = item.location {
            builder = builder.location(loc.clone());
        }
        if let Some(ref desc) = item.description {
            builder = builder.description(desc.clone());
        }

        builder.build()
    }

    /// Converts a [`RegistrarExamRecord`] into a `VEVENT` in `Asia/Shanghai` time.
    ///
    /// Standard Tsinghua exam sessions are mapped to Beijing wall-clock times:
    /// - Morning (`上午`): `08:00` – `10:00`
    /// - Afternoon (`下午`): `14:30` – `16:30`
    /// - Evening (`晚上`): `19:00` – `21:00`
    pub fn from_registrar_exam(
        exam: &RegistrarExamRecord,
        year: i32,
        dtstamp: DateTime<Utc>,
    ) -> Result<Self, IcsError> {
        let date = exam
            .schedule
            .date_in_year(year)
            .map_err(|_| IcsError::InvalidExamDate {
                year,
                month: exam.schedule.month,
                day: exam.schedule.day,
            })?;

        let (start_time, end_time) = exam_session_times(exam.schedule.session);
        let start_dt = NaiveDateTime::new(date, start_time);
        let end_dt = NaiveDateTime::new(date, end_time);

        let uid = format!(
            "exam-{}-{}-{:04}{:02}{:02}@thukit.tsinghua.edu.cn",
            exam.course_code, exam.course_sequence, year, exam.schedule.month, exam.schedule.day
        );
        let summary = format!("Exam: {} ({}-{})", exam.course_name, exam.course_code, exam.course_sequence);

        let mut desc_lines = vec![
            format!("Course: {} ({}-{})", exam.course_name, exam.course_code, exam.course_sequence),
            format!("Schedule: {}", exam.schedule.raw),
        ];
        if let Some(ref dept) = exam.department {
            desc_lines.push(format!("Department: {dept}"));
        }
        if let Some(ref instructor) = exam.instructor {
            desc_lines.push(format!("Instructor: {instructor}"));
        }
        if let Some(ref category) = exam.category {
            desc_lines.push(format!("Category: {category}"));
        }
        if let Some(headcount) = exam.headcount {
            desc_lines.push(format!("Headcount: {headcount}"));
        }

        IcsEventBuilder::new(uid, summary.clone(), IcsDateTime::beijing(start_dt))
            .dtstamp(dtstamp)
            .dtend(IcsDateTime::beijing(end_dt))
            .location(exam.location.clone())
            .description(desc_lines.join("\n"))
            .category("Exam")
            .status(IcsStatus::Confirmed)
            .alarm(IcsAlarm::display(60, format!("Upcoming exam: {}", exam.course_name))?)
            .build()
    }

    /// Renders this `VEVENT` as folded RFC 5545 lines (without trailing CRLF).
    fn render_lines(&self, out: &mut Vec<String>) {
        out.push("BEGIN:VEVENT".to_owned());
        out.push(fold_ics_line(&format!("UID:{}", sanitize_single_line(&self.uid))));
        out.push(fold_ics_line(&format!(
            "DTSTAMP:{}",
            self.dtstamp.format("%Y%m%dT%H%M%SZ")
        )));
        out.push(fold_ics_line(&self.dtstart.format_property("DTSTART")));
        if let Some(ref dtend) = self.dtend {
            out.push(fold_ics_line(&dtend.format_property("DTEND")));
        }
        out.push(fold_ics_line(&format!(
            "SUMMARY:{}",
            escape_ics_text(&self.summary)
        )));
        if let Some(ref description) = self.description {
            out.push(fold_ics_line(&format!(
                "DESCRIPTION:{}",
                escape_ics_text(description)
            )));
        }
        if let Some(ref location) = self.location {
            out.push(fold_ics_line(&format!(
                "LOCATION:{}",
                escape_ics_text(location)
            )));
        }
        if !self.categories.is_empty() {
            let escaped: Vec<String> = self.categories.iter().map(|c| escape_ics_text(c)).collect();
            out.push(fold_ics_line(&format!("CATEGORIES:{}", escaped.join(","))));
        }
        if let Some(status) = self.status {
            out.push(format!("STATUS:{}", status.as_str()));
        }
        for alarm in &self.alarms {
            out.push("BEGIN:VALARM".to_owned());
            out.push("ACTION:DISPLAY".to_owned());
            out.push(format!("TRIGGER:{}", alarm.trigger_duration()));
            out.push(fold_ics_line(&format!(
                "DESCRIPTION:{}",
                escape_ics_text(&alarm.description)
            )));
            out.push("END:VALARM".to_owned());
        }
        out.push("END:VEVENT".to_owned());
    }
}

/// An RFC 5545 `VCALENDAR` container holding zero or more [`IcsEvent`]s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcsCalendar {
    pub prodid: String,
    pub calscale: String,
    pub name: Option<String>,
    pub timezone_id: Option<String>,
    pub events: Vec<IcsEvent>,
}

impl Default for IcsCalendar {
    fn default() -> Self {
        Self::new()
    }
}

impl IcsCalendar {
    /// Creates an empty calendar with THUKit's standard `PRODID` and `GREGORIAN` scale.
    pub fn new() -> Self {
        Self {
            prodid: ICS_PRODID.to_owned(),
            calscale: ICS_CALSCALE.to_owned(),
            name: None,
            timezone_id: Some(DEFAULT_TIMEZONE_ID.to_owned()),
            events: Vec::new(),
        }
    }

    /// Sets the optional `X-WR-CALNAME` calendar display name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        let name = name.into();
        if !name.trim().is_empty() {
            self.name = Some(name);
        }
        self
    }

    /// Sets or clears the optional `X-WR-TIMEZONE` metadata property.
    pub fn with_timezone_id(mut self, tzid: Option<String>) -> Self {
        self.timezone_id = tzid;
        self
    }

    /// Appends an already-built [`IcsEvent`].
    pub fn add_event(&mut self, event: IcsEvent) {
        self.events.push(event);
    }

    /// Converts and appends all homework records that carry a due timestamp.
    pub fn add_learn_homeworks(
        &mut self,
        records: &[LearnHomeworkRecord],
        course_name: Option<&str>,
        dtstamp: DateTime<Utc>,
    ) -> usize {
        let mut added = 0;
        for record in records {
            if let Ok(event) = IcsEvent::from_learn_homework(record, course_name, dtstamp) {
                self.events.push(event);
                added += 1;
            }
        }
        added
    }

    /// Converts and appends all todo items that carry a due timestamp.
    pub fn add_todo_items(&mut self, todos: &[TodoItem], dtstamp: DateTime<Utc>) -> usize {
        let mut added = 0;
        for todo in todos {
            if let Ok(event) = IcsEvent::from_todo_item(todo, dtstamp) {
                self.events.push(event);
                added += 1;
            }
        }
        added
    }

    /// Converts and appends all schedule items.
    pub fn add_schedule_items(&mut self, items: &[ScheduleItem], dtstamp: DateTime<Utc>) -> usize {
        let mut added = 0;
        for item in items {
            if let Ok(event) = IcsEvent::from_schedule_item(item, dtstamp) {
                self.events.push(event);
                added += 1;
            }
        }
        added
    }

    /// Converts and appends all valid examination records for the given calendar year.
    pub fn add_registrar_exams(
        &mut self,
        exams: &[RegistrarExamRecord],
        year: i32,
        dtstamp: DateTime<Utc>,
    ) -> Result<usize, IcsError> {
        let mut added = 0;
        for exam in exams {
            let event = IcsEvent::from_registrar_exam(exam, year, dtstamp)?;
            self.events.push(event);
            added += 1;
        }
        Ok(added)
    }

    /// Serializes the calendar into an RFC 5545 `.ics` string with CRLF endings.
    pub fn to_ics_string(&self) -> String {
        let mut lines = Vec::with_capacity(8 + self.events.len() * 12);
        lines.push("BEGIN:VCALENDAR".to_owned());
        lines.push(format!("VERSION:{ICS_VERSION}"));
        lines.push(fold_ics_line(&format!(
            "PRODID:{}",
            sanitize_single_line(&self.prodid)
        )));
        lines.push(format!("CALSCALE:{}", sanitize_single_line(&self.calscale)));

        if let Some(ref name) = self.name {
            lines.push(fold_ics_line(&format!(
                "X-WR-CALNAME:{}",
                escape_ics_text(name)
            )));
        }
        if let Some(ref tzid) = self.timezone_id {
            lines.push(fold_ics_line(&format!(
                "X-WR-TIMEZONE:{}",
                sanitize_single_line(tzid)
            )));
        }

        for event in &self.events {
            event.render_lines(&mut lines);
        }

        lines.push("END:VCALENDAR".to_owned());
        let mut out = lines.join("\r\n");
        out.push_str("\r\n");
        out
    }
}

/// Escapes `TEXT` property values per RFC 5545 §3.3.11.
///
/// Escapes `\`, `;`, `,`, and converts CRLF/CR/LF line breaks into literal `\n`.
pub fn escape_ics_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// Folds a single RFC 5545 content line so that no physical line exceeds 75
/// UTF-8 octets, inserting `\r\n ` at UTF-8 character boundaries.
pub fn fold_ics_line(line: &str) -> String {
    if line.len() <= MAX_LINE_OCTETS {
        return line.to_owned();
    }

    let mut out = String::with_capacity(line.len() + (line.len() / MAX_LINE_OCTETS) * 3);
    let mut current_octets = 0usize;

    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        if current_octets > 0 && current_octets + ch_len > MAX_LINE_OCTETS {
            out.push_str("\r\n ");
            current_octets = 1; // leading single space octet on continuation line
        }
        out.push(ch);
        current_octets += ch_len;
    }

    out
}

fn sanitize_single_line(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n') && !c.is_control())
        .collect()
}

fn sanitize_param_value(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | ':' | ';' | '"') && !c.is_control())
        .collect()
}

fn homework_bucket_label(bucket: HomeworkBucket) -> &'static str {
    match bucket {
        HomeworkBucket::Pending => "Pending",
        HomeworkBucket::Submitted => "Submitted",
        HomeworkBucket::Graded => "Graded",
    }
}

fn format_beijing_human(dt: DateTime<Utc>) -> String {
    let offset = FixedOffset::east_opt(BEIJING_OFFSET_SECONDS).expect("valid +08:00 offset");
    dt.with_timezone(&offset)
        .format("%Y-%m-%d %H:%M UTC+8")
        .to_string()
}

fn exam_session_times(session: RegistrarExamSession) -> (NaiveTime, NaiveTime) {
    match session {
        RegistrarExamSession::Morning => (
            NaiveTime::from_hms_opt(8, 0, 0).expect("valid time"),
            NaiveTime::from_hms_opt(10, 0, 0).expect("valid time"),
        ),
        RegistrarExamSession::Afternoon => (
            NaiveTime::from_hms_opt(14, 30, 0).expect("valid time"),
            NaiveTime::from_hms_opt(16, 30, 0).expect("valid time"),
        ),
        RegistrarExamSession::Evening => (
            NaiveTime::from_hms_opt(19, 0, 0).expect("valid time"),
            NaiveTime::from_hms_opt(21, 0, 0).expect("valid time"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TodoPriority;
    use crate::registrar_client::registrar_exam::{
        RegistrarExamRecordSource, RegistrarExamSchedule, RegistrarExamWeekday,
    };
    use uuid::Uuid;

    fn fixed_stamp() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap()
    }

    #[test]
    fn escapes_rfc5545_special_characters_and_newlines() {
        let raw = "Room 101, Building A; Note: C:\\dir\\file\r\nLine 2\nLine 3";
        let escaped = escape_ics_text(raw);
        assert_eq!(
            escaped,
            "Room 101\\, Building A\\; Note: C:\\\\dir\\\\file\\nLine 2\\nLine 3"
        );
    }

    #[test]
    fn folds_ascii_and_multibyte_utf8_lines_within_75_octets() {
        let ascii = format!("SUMMARY:{}", "A".repeat(160));
        let folded_ascii = fold_ics_line(&ascii);
        for segment in folded_ascii.split("\r\n") {
            assert!(
                segment.len() <= MAX_LINE_OCTETS,
                "segment exceeded 75 octets: {} bytes",
                segment.len()
            );
        }
        assert_eq!(folded_ascii.replace("\r\n ", ""), ascii);

        // Each Chinese char is 3 bytes; folding must never split inside a code point.
        let chinese = format!("DESCRIPTION:{}", "清华大学软件学院课程作业提交截止提醒".repeat(5));
        let folded_cn = fold_ics_line(&chinese);
        let segments: Vec<&str> = folded_cn.split("\r\n").collect();
        assert!(segments.len() >= 3);
        for (idx, segment) in segments.iter().enumerate() {
            assert!(
                segment.len() <= MAX_LINE_OCTETS,
                "Chinese segment {idx} exceeded 75 octets: {} bytes",
                segment.len()
            );
            if idx > 0 {
                assert!(segment.starts_with(' '));
            }
        }
        assert_eq!(folded_cn.replace("\r\n ", ""), chinese);
    }

    #[test]
    fn formats_utc_zoned_and_all_day_timestamps_and_valarm() {
        let mut cal = IcsCalendar::new().with_name("Tsinghua Deadlines");

        let utc_event = IcsEvent::builder(
            "utc-1@thukit.tsinghua.edu.cn",
            "Lab Report, Part 1; Draft",
            IcsDateTime::utc(Utc.with_ymd_and_hms(2026, 6, 15, 15, 30, 0).unwrap()),
        )
        .dtstamp(fixed_stamp())
        .dtend(IcsDateTime::utc(
            Utc.with_ymd_and_hms(2026, 6, 15, 16, 0, 0).unwrap(),
        ))
        .location("FIT Building, Room 1-202")
        .alarm(IcsAlarm::display(30, "Submit report").unwrap())
        .alarm(IcsAlarm::display(120, "Two hours left").unwrap())
        .alarm(IcsAlarm::display(1440, "Tomorrow").unwrap())
        .build()
        .unwrap();

        let all_day_event = IcsEvent::builder(
            "allday-1@thukit.tsinghua.edu.cn",
            "Tsinghua Anniversary",
            IcsDateTime::all_day(NaiveDate::from_ymd_opt(2026, 4, 26).unwrap()),
        )
        .dtstamp(fixed_stamp())
        .dtend(IcsDateTime::all_day(
            NaiveDate::from_ymd_opt(2026, 4, 27).unwrap(),
        ))
        .build()
        .unwrap();

        cal.add_event(utc_event);
        cal.add_event(all_day_event);

        let ics = cal.to_ics_string();
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(ics.contains("VERSION:2.0\r\n"));
        assert!(ics.contains("PRODID:-//THUKit//Tsinghua Calendar//EN\r\n"));
        assert!(ics.contains("CALSCALE:GREGORIAN\r\n"));
        assert!(ics.contains("X-WR-CALNAME:Tsinghua Deadlines\r\n"));
        assert!(ics.contains("DTSTART:20260615T153000Z\r\n"));
        assert!(ics.contains("DTEND:20260615T160000Z\r\n"));
        assert!(ics.contains("SUMMARY:Lab Report\\, Part 1\\; Draft\r\n"));
        assert!(ics.contains("TRIGGER:-PT30M\r\n"));
        assert!(ics.contains("TRIGGER:-PT2H\r\n"));
        assert!(ics.contains("TRIGGER:-P1D\r\n"));
        assert!(ics.contains("DTSTART;VALUE=DATE:20260426\r\n"));
        assert!(ics.contains("DTEND;VALUE=DATE:20260427\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
    }

    #[test]
    fn converts_learn_homework_and_todo_items() {
        let hw = LearnHomeworkRecord {
            student_id: Some("xszy-9981".to_owned()),
            base_id: Some("base-123".to_owned()),
            title: Some("PA3: Page Table".to_owned()),
            due_at: Some(Utc.with_ymd_and_hms(2026, 5, 20, 15, 59, 0).unwrap()),
            late_due_at: Some(Utc.with_ymd_and_hms(2026, 5, 22, 15, 59, 0).unwrap()),
            submitted_at: None,
            graded_at: None,
            created_at: None,
            bucket: HomeworkBucket::Pending,
            grade: None,
            grade_level: None,
            grader_name: None,
            grade_content: None,
            is_late_submission: false,
        };

        let event = IcsEvent::from_learn_homework(&hw, Some("Operating Systems"), fixed_stamp())
            .expect("homework should convert");
        assert_eq!(event.uid, "learn-hw-xszy-9981@thukit.tsinghua.edu.cn");
        assert_eq!(event.summary, "[Operating Systems] PA3: Page Table");
        assert_eq!(event.alarms.len(), 1);
        assert_eq!(event.alarms[0].trigger_duration(), "-PT1H");
        assert!(event.description.as_deref().unwrap().contains("Late deadline:"));

        let hw_no_due = LearnHomeworkRecord {
            due_at: None,
            late_due_at: None,
            ..hw
        };
        assert_eq!(
            IcsEvent::from_learn_homework(&hw_no_due, None, fixed_stamp()),
            Err(IcsError::MissingTimestamp)
        );

        let todo = TodoItem {
            id: Uuid::nil(),
            title: "Submit thesis proposal".to_owned(),
            description: Some("Upload PDF to portal".to_owned()),
            status: TodoStatus::InProgress,
            priority: TodoPriority::High,
            due_at: Some(Utc.with_ymd_and_hms(2026, 6, 10, 10, 0, 0).unwrap()),
            course_id: None,
            created_at: fixed_stamp(),
            updated_at: fixed_stamp(),
        };
        let todo_event = IcsEvent::from_todo_item(&todo, fixed_stamp()).unwrap();
        assert_eq!(todo_event.summary, "Submit thesis proposal");
        assert_eq!(todo_event.alarms.len(), 1);
        assert_eq!(todo_event.alarms[0].trigger_duration(), "-PT30M");
    }

    #[test]
    fn converts_registrar_exam_record_with_beijing_tzid() {
        let exam = RegistrarExamRecord {
            source: RegistrarExamRecordSource::HtmlPage,
            course_code: "30240243".to_owned(),
            course_sequence: "0".to_owned(),
            course_name: "编译原理".to_owned(),
            schedule: RegistrarExamSchedule {
                month: 6,
                day: 22,
                weekday: RegistrarExamWeekday::Monday,
                session: RegistrarExamSession::Afternoon,
                raw: "06.22周一(下午)".to_owned(),
            },
            location: "六教6A213".to_owned(),
            department: Some("计算机系".to_owned()),
            category: Some("期末考试".to_owned()),
            instructor: Some("张老师".to_owned()),
            headcount: Some(95),
        };

        let event = IcsEvent::from_registrar_exam(&exam, 2026, fixed_stamp()).unwrap();
        assert_eq!(event.uid, "exam-30240243-0-20260622@thukit.tsinghua.edu.cn");
        assert_eq!(event.location.as_deref(), Some("六教6A213"));
        assert_eq!(event.alarms.len(), 1);

        let mut cal = IcsCalendar::new();
        cal.add_event(event);
        let ics = cal.to_ics_string();
        assert!(ics.contains("DTSTART;TZID=Asia/Shanghai:20260622T143000\r\n"));
        assert!(ics.contains("DTEND;TZID=Asia/Shanghai:20260622T163000\r\n"));
        assert!(ics.contains("LOCATION:六教6A213\r\n"));
        assert!(ics.contains("BEGIN:VALARM\r\n"));
    }

    #[test]
    fn rejects_invalid_builder_inputs() {
        let start = IcsDateTime::utc(Utc.with_ymd_and_hms(2026, 6, 2, 10, 0, 0).unwrap());
        let earlier = IcsDateTime::utc(Utc.with_ymd_and_hms(2026, 6, 2, 9, 0, 0).unwrap());

        assert_eq!(
            IcsEvent::builder("", "Title", start.clone()).build(),
            Err(IcsError::EmptyUid)
        );
        assert_eq!(
            IcsEvent::builder("uid-1", "   ", start.clone()).build(),
            Err(IcsError::EmptySummary)
        );
        assert_eq!(
            IcsEvent::builder("uid-1", "Title", start).dtend(earlier).build(),
            Err(IcsError::EndBeforeStart)
        );
        assert_eq!(
            IcsAlarm::display(0, "bad"),
            Err(IcsError::InvalidAlarmMinutes)
        );
    }
}
