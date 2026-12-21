//! Curated, context-bound Learn types for the public SDK.

use std::{fmt, time::Duration};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::error::{Error, ErrorCode, Service};

const MAX_SELECTOR_LENGTH: usize = 256;
const HOMEWORK_REF_AGE: Duration = Duration::from_secs(300);
const COURSE_FILE_REF_AGE: Duration = Duration::from_secs(300);

/// An opaque course selector returned by this client's latest course read.
/// The upstream course identifier and client binding remain private.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseRef {
    client_id: Uuid,
    generation: u64,
    course_id: String,
}

impl CourseRef {
    pub(crate) fn new(client_id: Uuid, generation: u64, course_id: String) -> Self {
        Self {
            client_id,
            generation,
            course_id,
        }
    }

    pub(crate) fn belongs_to(&self, client_id: Uuid, generation: u64) -> bool {
        self.client_id == client_id && self.generation == generation
    }

    pub(crate) fn course_id(&self) -> &str {
        &self.course_id
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}

impl fmt::Debug for CourseRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseRef")
            .field("selector", &"[opaque]")
            .finish()
    }
}

/// A course in one authenticated Learn observation.
#[derive(Clone, PartialEq, Eq)]
pub struct Course {
    reference: CourseRef,
    code: Option<String>,
    title: String,
    instructor: Option<String>,
    semester: Option<String>,
}

impl Course {
    pub(crate) fn new(
        reference: CourseRef,
        code: Option<String>,
        title: String,
        instructor: Option<String>,
        semester: Option<String>,
    ) -> Self {
        Self {
            reference,
            code,
            title,
            instructor,
            semester,
        }
    }

    /// Returns the opaque selector to use for reads belonging to this course.
    pub fn reference(&self) -> &CourseRef {
        &self.reference
    }

    /// Returns the display course code when Learn supplied one.
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// Returns the course title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the instructor name when Learn supplied one.
    pub fn instructor(&self) -> Option<&str> {
        self.instructor.as_deref()
    }

    /// Returns the semester label attached to this course when available.
    pub fn semester(&self) -> Option<&str> {
        self.semester.as_deref()
    }
}

impl fmt::Debug for Course {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Course")
            .field("reference", &self.reference)
            .field("title", &self.title)
            .field("code_present", &self.code.is_some())
            .field("instructor_present", &self.instructor.is_some())
            .field("semester_present", &self.semester.is_some())
            .finish()
    }
}

/// The current Learn course directory returned by one successful read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseCatalog {
    semester: String,
    courses: Vec<Course>,
}

impl CourseCatalog {
    pub(crate) fn new(semester: String, courses: Vec<Course>) -> Self {
        Self { semester, courses }
    }

    /// Returns the semester selected by the verified Learn runtime.
    pub fn semester(&self) -> &str {
        &self.semester
    }

    /// Returns all courses included in this complete directory observation.
    pub fn courses(&self) -> &[Course] {
        &self.courses
    }
}

/// One announcement associated with a Learn course.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseAnnouncement {
    course_id: String,
    announcement_id: String,
    title: String,
    publisher: Option<String>,
    content: Option<String>,
    published_at: DateTime<Utc>,
    expires_at: Option<DateTime<Utc>>,
    read: Option<bool>,
    important: Option<bool>,
    favorited: Option<bool>,
    attachment_name: Option<String>,
    expired: bool,
}

impl CourseAnnouncement {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        course_id: String,
        announcement_id: String,
        title: String,
        publisher: Option<String>,
        content: Option<String>,
        published_at: DateTime<Utc>,
        expires_at: Option<DateTime<Utc>>,
        read: Option<bool>,
        important: Option<bool>,
        favorited: Option<bool>,
        attachment_name: Option<String>,
        expired: bool,
    ) -> Self {
        Self {
            course_id,
            announcement_id,
            title,
            publisher,
            content,
            published_at,
            expires_at,
            read,
            important,
            favorited,
            attachment_name,
            expired,
        }
    }

    /// Returns the owning Learn course ID.
    pub fn course_id(&self) -> &str {
        &self.course_id
    }

    /// Returns the Learn announcement ID.
    pub fn announcement_id(&self) -> &str {
        &self.announcement_id
    }

    /// Returns the attachment display name when the announcement has an attachment.
    pub fn attachment_name(&self) -> Option<&str> {
        self.attachment_name.as_deref()
    }

    /// Returns the announcement title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the publisher when Learn supplied one.
    pub fn publisher(&self) -> Option<&str> {
        self.publisher.as_deref()
    }

    /// Returns the plain-text content when available from this result.
    pub fn content(&self) -> Option<&str> {
        self.content.as_deref()
    }

    /// Returns the publication time in UTC.
    pub fn published_at(&self) -> DateTime<Utc> {
        self.published_at
    }

    /// Returns the expiration time when Learn supplied one.
    pub fn expires_at(&self) -> Option<DateTime<Utc>> {
        self.expires_at
    }

    /// Returns the current-account read flag when Learn supplied it.
    pub fn is_read(&self) -> Option<bool> {
        self.read
    }

    /// Returns the important flag when Learn supplied it.
    pub fn is_important(&self) -> Option<bool> {
        self.important
    }

    /// Returns the current-account favorite flag when Learn supplied it.
    pub fn is_favorited(&self) -> Option<bool> {
        self.favorited
    }

    /// Returns whether Learn marked the announcement expired.
    pub fn is_expired(&self) -> bool {
        self.expired
    }
}

impl fmt::Debug for CourseAnnouncement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseAnnouncement")
            .field("published_at", &self.published_at)
            .field("expires_at", &self.expires_at)
            .field("content_present", &self.content.is_some())
            .field("read", &self.read)
            .field("important", &self.important)
            .field("favorited", &self.favorited)
            .field("expired", &self.expired)
            .finish()
    }
}

/// Active and expired announcements from one course read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseAnnouncements {
    items: Vec<CourseAnnouncement>,
}

impl CourseAnnouncements {
    pub(crate) fn new(items: Vec<CourseAnnouncement>) -> Self {
        Self { items }
    }

    /// Returns all announcements included in this service observation.
    pub fn items(&self) -> &[CourseAnnouncement] {
        &self.items
    }
}

/// A short-lived opaque selector for one course file from this client's most
/// recent file-list observation. The upstream file and course IDs stay private.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseFileRef {
    client_id: Uuid,
    course_generation: u64,
    file_generation: u64,
    course_id: String,
    file_id: String,
    selected_at: std::time::Instant,
}

impl CourseFileRef {
    pub(crate) fn new(
        client_id: Uuid,
        course_generation: u64,
        file_generation: u64,
        course_id: String,
        file_id: String,
    ) -> Self {
        Self {
            client_id,
            course_generation,
            file_generation,
            course_id,
            file_id,
            selected_at: std::time::Instant::now(),
        }
    }

    pub(crate) fn belongs_to(
        &self,
        client_id: Uuid,
        course_generation: u64,
        file_generation: u64,
    ) -> bool {
        self.client_id == client_id
            && self.course_generation == course_generation
            && self.file_generation == file_generation
            && self.selected_at.elapsed() < COURSE_FILE_REF_AGE
    }

    pub(crate) fn course_id(&self) -> &str {
        &self.course_id
    }

    pub(crate) fn course_generation(&self) -> u64 {
        self.course_generation
    }

    pub(crate) fn file_id(&self) -> &str {
        &self.file_id
    }
}

impl fmt::Debug for CourseFileRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseFileRef")
            .field("selector", &"[opaque]")
            .finish()
    }
}

/// One file entry from a verified, bounded course-file read.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseFile {
    reference: CourseFileRef,
    title: String,
    suggested_filename: String,
    description: Option<String>,
    size_label: Option<String>,
    uploaded_at_label: Option<String>,
    file_type: Option<String>,
}

impl CourseFile {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        reference: CourseFileRef,
        title: String,
        suggested_filename: String,
        description: Option<String>,
        size_label: Option<String>,
        uploaded_at_label: Option<String>,
        file_type: Option<String>,
    ) -> Self {
        Self {
            reference,
            title,
            suggested_filename,
            description,
            size_label,
            uploaded_at_label,
            file_type,
        }
    }

    /// Returns the opaque selector to pass to an explicit save operation.
    pub fn reference(&self) -> &CourseFileRef {
        &self.reference
    }

    /// Returns the display title reported by Learn.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns a sanitized filename suggestion; callers still choose the save path.
    pub fn suggested_filename(&self) -> &str {
        &self.suggested_filename
    }

    /// Returns the description when Learn supplied one.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Returns the source's display size label when available.
    pub fn size_label(&self) -> Option<&str> {
        self.size_label.as_deref()
    }

    /// Returns the source's displayed upload time without inferring a timezone.
    pub fn uploaded_at_label(&self) -> Option<&str> {
        self.uploaded_at_label.as_deref()
    }

    /// Returns the media/file-type label when Learn supplied one.
    pub fn file_type(&self) -> Option<&str> {
        self.file_type.as_deref()
    }
}

impl fmt::Debug for CourseFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseFile")
            .field("reference", &self.reference)
            .field("title_present", &!self.title.is_empty())
            .field("description_present", &self.description.is_some())
            .field("size_present", &self.size_label.is_some())
            .field("uploaded_at_present", &self.uploaded_at_label.is_some())
            .field("file_type_present", &self.file_type.is_some())
            .finish()
    }
}

/// Course files returned by one live Learn observation.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseFiles {
    items: Vec<CourseFile>,
}

impl CourseFiles {
    pub(crate) fn new(items: Vec<CourseFile>) -> Self {
        Self { items }
    }

    /// Returns the file entries included in this observation.
    pub fn items(&self) -> &[CourseFile] {
        &self.items
    }
}

impl fmt::Debug for CourseFiles {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseFiles")
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// One course-file category label. Category selectors remain internal because
/// the public API currently exposes no category-specific file query.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseFileCategory {
    title: String,
}

impl CourseFileCategory {
    pub(crate) fn new(title: String) -> Self {
        Self { title }
    }

    /// Returns the category's display label.
    pub fn title(&self) -> &str {
        &self.title
    }
}

impl fmt::Debug for CourseFileCategory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseFileCategory")
            .field("title_present", &!self.title.is_empty())
            .finish()
    }
}

/// Categories from one course's verified category endpoint.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseFileCategories {
    items: Vec<CourseFileCategory>,
}

impl CourseFileCategories {
    pub(crate) fn new(items: Vec<CourseFileCategory>) -> Self {
        Self { items }
    }

    /// Returns the categories included in this observation.
    pub fn items(&self) -> &[CourseFileCategory] {
        &self.items
    }
}

impl fmt::Debug for CourseFileCategories {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseFileCategories")
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// Confirmation returned after a course file was safely saved to the
/// caller-selected destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedCourseFile {
    bytes_written: u64,
}

impl SavedCourseFile {
    pub(crate) fn new(bytes_written: u64) -> Self {
        Self { bytes_written }
    }

    /// Returns the number of bytes written to the explicitly selected path.
    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }
}

/// One discussion topic in a course's live discussion-list observation.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseDiscussion {
    selector: String,
    title: String,
    publisher: String,
    published_at_label: String,
    last_reply_at_label: Option<String>,
    reply_count: u32,
}

impl CourseDiscussion {
    pub(crate) fn new(
        selector: String,
        title: String,
        publisher: String,
        published_at_label: String,
        last_reply_at_label: Option<String>,
        reply_count: u32,
    ) -> Self {
        Self {
            selector,
            title,
            publisher,
            published_at_label,
            last_reply_at_label,
            reply_count,
        }
    }

    /// Returns the discussion topic selector used to load detail and replies.
    pub fn selector(&self) -> &str {
        &self.selector
    }

    /// Returns the discussion title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the display name of the publisher.
    pub fn publisher(&self) -> &str {
        &self.publisher
    }

    /// Returns the source's displayed publication time without inferring a timezone.
    pub fn published_at_label(&self) -> &str {
        &self.published_at_label
    }

    /// Returns the source's displayed last-reply time when available.
    pub fn last_reply_at_label(&self) -> Option<&str> {
        self.last_reply_at_label.as_deref()
    }

    /// Returns the verified reply count.
    pub fn reply_count(&self) -> u32 {
        self.reply_count
    }
}

impl fmt::Debug for CourseDiscussion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseDiscussion")
            .field("selector_present", &!self.selector.is_empty())
            .field("title_present", &!self.title.is_empty())
            .field("publisher_present", &!self.publisher.is_empty())
            .field("published_at_present", &!self.published_at_label.is_empty())
            .field("last_reply_at_present", &self.last_reply_at_label.is_some())
            .field("reply_count", &self.reply_count)
            .finish()
    }
}

/// One reply inside a Learn course discussion thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseDiscussionReply {
    /// Reply identifier / selector.
    pub selector: String,
    /// Optional 1-based floor number.
    pub floor: Option<u32>,
    /// Display name of the reply author.
    pub author_name: String,
    /// Source's displayed publication timestamp.
    pub published_at: String,
    /// Reply body text (or HTML/plain content as returned by Learn).
    pub content: String,
}

/// Full detail and replies for one Learn course discussion topic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseDiscussionDetail {
    /// Course identifier.
    pub course_id: String,
    /// Discussion topic selector.
    pub selector: String,
    /// Discussion topic title.
    pub title: String,
    /// Optional board / forum name.
    pub board_name: Option<String>,
    /// Display name of the topic author.
    pub author_name: String,
    /// Source's displayed publication timestamp.
    pub published_at: String,
    /// Topic body content.
    pub content: String,
    /// Total reply count.
    pub reply_count: u32,
    /// Total view count.
    pub view_count: u32,
    /// Replies in thread order.
    pub replies: Vec<CourseDiscussionReply>,
}

/// Discussion topics returned for one course.
#[derive(Clone, PartialEq, Eq)]
pub struct CourseDiscussions {
    items: Vec<CourseDiscussion>,
}

impl CourseDiscussions {
    pub(crate) fn new(items: Vec<CourseDiscussion>) -> Self {
        Self { items }
    }

    /// Returns the topics included in this observation.
    pub fn items(&self) -> &[CourseDiscussion] {
        &self.items
    }
}

impl fmt::Debug for CourseDiscussions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseDiscussions")
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// The business state of a student assignment in Learn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HomeworkState {
    /// Assignment is awaiting a submission.
    Pending,
    /// Assignment has been submitted and is not yet graded.
    Submitted,
    /// Assignment has been graded.
    Graded,
}

/// A short-lived selector for the detail of one Learn assignment.
///
/// A reference is valid only for its creating Client, latest course directory,
/// and latest homework list. Its upstream selector and IDs are never exposed.
#[derive(Clone, PartialEq, Eq)]
pub struct HomeworkRef {
    client_id: Uuid,
    course_generation: u64,
    homework_generation: u64,
    course_id: String,
    selector: String,
    detail_available: bool,
    selected_at: std::time::Instant,
}

impl HomeworkRef {
    pub(crate) fn new(
        client_id: Uuid,
        course_generation: u64,
        homework_generation: u64,
        course_id: String,
        selector: String,
        detail_available: bool,
    ) -> Self {
        Self::new_at(
            client_id,
            course_generation,
            homework_generation,
            course_id,
            selector,
            detail_available,
            std::time::Instant::now(),
        )
    }

    pub(crate) fn new_at(
        client_id: Uuid,
        course_generation: u64,
        homework_generation: u64,
        course_id: String,
        selector: String,
        detail_available: bool,
        selected_at: std::time::Instant,
    ) -> Self {
        Self {
            client_id,
            course_generation,
            homework_generation,
            course_id,
            selector,
            detail_available,
            selected_at,
        }
    }

    pub(crate) fn belongs_to(
        &self,
        client_id: Uuid,
        course_generation: u64,
        homework_generation: u64,
    ) -> bool {
        self.client_id == client_id
            && self.course_generation == course_generation
            && self.homework_generation == homework_generation
            && self.selected_at.elapsed() < HOMEWORK_REF_AGE
    }

    pub(crate) fn course_id(&self) -> &str {
        &self.course_id
    }

    pub(crate) fn course_generation(&self) -> u64 {
        self.course_generation
    }

    pub(crate) fn selector(&self) -> &str {
        &self.selector
    }

    /// Returns whether Learn supplied the identifiers required to read detail.
    pub fn detail_available(&self) -> bool {
        self.detail_available
    }
}

impl fmt::Debug for HomeworkRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HomeworkRef")
            .field("selector", &"[opaque]")
            .field("detail_available", &self.detail_available)
            .finish()
    }
}

/// Formats a numeric grade or level label into a concise human-readable string.
pub(crate) fn format_homework_grade_display(
    grade: Option<f64>,
    grade_level: Option<&str>,
) -> Option<String> {
    if let Some(level) = grade_level.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(score) = grade.filter(|v| v.is_finite()) {
            let formatted = format_numeric_grade(score);
            return Some(format!("{formatted} ({level})"));
        }
        return Some(level.to_owned());
    }
    grade.filter(|v| v.is_finite()).map(format_numeric_grade)
}

fn format_numeric_grade(score: f64) -> String {
    if (score - score.round()).abs() < 1e-6 {
        format!("{}", score.round() as i64)
    } else {
        let s = format!("{score:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// One assignment from a complete, live Learn homework read.
#[derive(Clone, PartialEq)]
pub struct Homework {
    reference: HomeworkRef,
    title: String,
    state: HomeworkState,
    due_at: DateTime<Utc>,
    late_due_at: Option<DateTime<Utc>>,
    submitted_at: Option<DateTime<Utc>>,
    graded_at: Option<DateTime<Utc>>,
    grade: Option<f64>,
    grade_level: Option<String>,
    grader_name: Option<String>,
    grade_content: Option<String>,
    is_late_submission: bool,
}

impl Homework {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        reference: HomeworkRef,
        title: String,
        state: HomeworkState,
        due_at: DateTime<Utc>,
        late_due_at: Option<DateTime<Utc>>,
        submitted_at: Option<DateTime<Utc>>,
        graded_at: Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            reference,
            title,
            state,
            due_at,
            late_due_at,
            submitted_at,
            graded_at,
            grade: None,
            grade_level: None,
            grader_name: None,
            grade_content: None,
            is_late_submission: false,
        }
    }

    pub(crate) fn with_grading(
        mut self,
        grade: Option<f64>,
        grade_level: Option<String>,
        grader_name: Option<String>,
        grade_content: Option<String>,
        is_late_submission: bool,
    ) -> Self {
        self.grade = grade;
        self.grade_level = grade_level;
        self.grader_name = grader_name;
        self.grade_content = grade_content;
        self.is_late_submission = is_late_submission;
        self
    }

    /// Returns the short-lived opaque selector for this homework item.
    pub fn reference(&self) -> &HomeworkRef {
        &self.reference
    }

    /// Returns the assignment title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the normalized assignment state.
    pub fn state(&self) -> HomeworkState {
        self.state
    }

    /// Returns the required deadline in UTC.
    pub fn due_at(&self) -> DateTime<Utc> {
        self.due_at
    }

    /// Returns the later deadline, if the service supplied one.
    pub fn late_due_at(&self) -> Option<DateTime<Utc>> {
        self.late_due_at
    }

    /// Returns the submission time when the assignment was submitted.
    pub fn submitted_at(&self) -> Option<DateTime<Utc>> {
        self.submitted_at
    }

    /// Returns the grading time when the assignment was graded.
    pub fn graded_at(&self) -> Option<DateTime<Utc>> {
        self.graded_at
    }

    /// Returns the numeric score when Learn returned a numeric grade.
    pub fn grade(&self) -> Option<f64> {
        self.grade
    }

    /// Returns the level/text grade label (e.g. `"A+"`, `"优秀"`, `"已阅"`) when present.
    pub fn grade_level(&self) -> Option<&str> {
        self.grade_level.as_deref()
    }

    /// Returns a formatted grade label combining numeric score and/or level.
    pub fn grade_display(&self) -> Option<String> {
        format_homework_grade_display(self.grade, self.grade_level.as_deref())
    }

    /// Returns the grader teacher/TA name when present.
    pub fn grader_name(&self) -> Option<&str> {
        self.grader_name.as_deref()
    }

    /// Returns the teacher's grading comment when present.
    pub fn grade_content(&self) -> Option<&str> {
        self.grade_content.as_deref()
    }

    /// Returns true if the submission was marked as late.
    pub fn is_late_submission(&self) -> bool {
        self.is_late_submission
    }

    /// Returns whether a detail read is available for this assignment.
    pub fn detail_available(&self) -> bool {
        self.reference.detail_available()
    }
}

impl fmt::Debug for Homework {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Homework")
            .field("reference", &self.reference)
            .field("title_present", &!self.title.is_empty())
            .field("state", &self.state)
            .field("due_at", &self.due_at)
            .field("late_due_at_present", &self.late_due_at.is_some())
            .field("submitted_at_present", &self.submitted_at.is_some())
            .field("graded_at_present", &self.graded_at.is_some())
            .finish()
    }
}

/// A complete homework list for one course.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeworkList {
    items: Vec<Homework>,
}

impl HomeworkList {
    pub(crate) fn new(items: Vec<Homework>) -> Self {
        Self { items }
    }

    /// Returns every assignment included in this complete service response.
    pub fn items(&self) -> &[Homework] {
        &self.items
    }
}

/// Stable kind for a read-only attachment listed on an assignment detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HomeworkAttachmentKind {
    /// File attached to the assignment prompt.
    Assignment,
    /// File attached to a reference answer.
    Answer,
    /// File submitted by the student.
    Submitted,
    /// File attached to grading feedback.
    Grade,
}

/// Metadata for an attachment. Download and preview URLs are not public.
#[derive(Clone, PartialEq, Eq)]
pub struct HomeworkAttachment {
    kind: HomeworkAttachmentKind,
    name: String,
    size: Option<String>,
}

impl HomeworkAttachment {
    pub(crate) fn new(kind: HomeworkAttachmentKind, name: String, size: Option<String>) -> Self {
        Self { kind, name, size }
    }

    /// Returns the attachment's assignment section.
    pub fn kind(&self) -> HomeworkAttachmentKind {
        self.kind
    }

    /// Returns its display filename.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the size label when Learn supplied one.
    pub fn size(&self) -> Option<&str> {
        self.size.as_deref()
    }
}

impl fmt::Debug for HomeworkAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HomeworkAttachment")
            .field("kind", &self.kind)
            .field("name_present", &!self.name.is_empty())
            .field("size_present", &self.size.is_some())
            .finish()
    }
}

/// Read-only detail fields for a homework item selected from the latest list.
#[derive(Clone, PartialEq)]
pub struct HomeworkDetail {
    description: Option<String>,
    answer_content: Option<String>,
    submitted_content: Option<String>,
    grade: Option<f64>,
    grade_level: Option<String>,
    grader_name: Option<String>,
    grade_content: Option<String>,
    graded_at: Option<DateTime<Utc>>,
    attachments: Vec<HomeworkAttachment>,
}

impl HomeworkDetail {
    pub(crate) fn new(
        description: Option<String>,
        answer_content: Option<String>,
        submitted_content: Option<String>,
        attachments: Vec<HomeworkAttachment>,
    ) -> Self {
        Self {
            description,
            answer_content,
            submitted_content,
            grade: None,
            grade_level: None,
            grader_name: None,
            grade_content: None,
            graded_at: None,
            attachments,
        }
    }

    pub(crate) fn with_grading(
        mut self,
        grade: Option<f64>,
        grade_level: Option<String>,
        grader_name: Option<String>,
        grade_content: Option<String>,
        graded_at: Option<DateTime<Utc>>,
    ) -> Self {
        self.grade = grade;
        self.grade_level = grade_level;
        self.grader_name = grader_name;
        self.grade_content = grade_content;
        self.graded_at = graded_at;
        self
    }

    /// Returns the numeric score when graded numerically.
    pub fn grade(&self) -> Option<f64> {
        self.grade
    }

    /// Returns the grade level label (e.g. `"A+"`, `"已阅"`) when present.
    pub fn grade_level(&self) -> Option<&str> {
        self.grade_level.as_deref()
    }

    /// Returns a formatted grade label combining numeric score and/or level.
    pub fn grade_display(&self) -> Option<String> {
        format_homework_grade_display(self.grade, self.grade_level.as_deref())
    }

    /// Returns the grader name when present.
    pub fn grader_name(&self) -> Option<&str> {
        self.grader_name.as_deref()
    }

    /// Returns the teacher's grading comment when present.
    pub fn grade_content(&self) -> Option<&str> {
        self.grade_content.as_deref()
    }

    /// Returns the grading timestamp in UTC when present.
    pub fn graded_at(&self) -> Option<DateTime<Utc>> {
        self.graded_at
    }

    /// Returns the assignment description when present.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Returns reference-answer text when the service exposes it.
    pub fn answer_content(&self) -> Option<&str> {
        self.answer_content.as_deref()
    }

    /// Returns the student's submitted text when the service exposes it.
    pub fn submitted_content(&self) -> Option<&str> {
        self.submitted_content.as_deref()
    }

    /// Returns attachment metadata without exposing protocol URLs.
    pub fn attachments(&self) -> &[HomeworkAttachment] {
        &self.attachments
    }
}

impl fmt::Debug for HomeworkDetail {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HomeworkDetail")
            .field("description_present", &self.description.is_some())
            .field("answer_content_present", &self.answer_content.is_some())
            .field(
                "submitted_content_present",
                &self.submitted_content.is_some(),
            )
            .field("attachment_count", &self.attachments.len())
            .field("grade_present", &self.grade.is_some())
            .field("grade_level_present", &self.grade_level.is_some())
            .finish()
    }
}

/// Course-level homework grade summary and itemized graded/ungraded assignments.
#[derive(Clone, PartialEq)]
pub struct HomeworkGradeReport {
    total_count: u32,
    graded_count: u32,
    numeric_graded_count: u32,
    average_grade: Option<f64>,
    highest_grade: Option<f64>,
    lowest_grade: Option<f64>,
    items: Vec<Homework>,
}

impl HomeworkGradeReport {
    pub(crate) fn from_items(items: Vec<Homework>) -> Self {
        let total_count = items.len() as u32;
        let graded_count = items
            .iter()
            .filter(|h| {
                h.state() == HomeworkState::Graded
                    || h.grade().is_some()
                    || h.grade_level().is_some()
            })
            .count() as u32;
        let numeric: Vec<f64> = items
            .iter()
            .filter_map(Homework::grade)
            .filter(|v| v.is_finite())
            .collect();
        let numeric_graded_count = numeric.len() as u32;
        let (average_grade, highest_grade, lowest_grade) = if numeric.is_empty() {
            (None, None, None)
        } else {
            let sum: f64 = numeric.iter().sum();
            let avg = (sum / numeric.len() as f64 * 100.0).round() / 100.0;
            let max = numeric.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let min = numeric.iter().copied().fold(f64::INFINITY, f64::min);
            (Some(avg), Some(max), Some(min))
        };
        Self {
            total_count,
            graded_count,
            numeric_graded_count,
            average_grade,
            highest_grade,
            lowest_grade,
            items,
        }
    }

    pub fn total_count(&self) -> u32 {
        self.total_count
    }

    pub fn graded_count(&self) -> u32 {
        self.graded_count
    }

    pub fn numeric_graded_count(&self) -> u32 {
        self.numeric_graded_count
    }

    pub fn average_grade(&self) -> Option<f64> {
        self.average_grade
    }

    pub fn highest_grade(&self) -> Option<f64> {
        self.highest_grade
    }

    pub fn lowest_grade(&self) -> Option<f64> {
        self.lowest_grade
    }

    pub fn items(&self) -> &[Homework] {
        &self.items
    }
}

impl fmt::Debug for HomeworkGradeReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HomeworkGradeReport")
            .field("total_count", &self.total_count)
            .field("graded_count", &self.graded_count)
            .field("numeric_graded_count", &self.numeric_graded_count)
            .field("average_grade", &self.average_grade)
            .finish()
    }
}

pub(crate) fn parse_required_time(value: &str) -> Result<DateTime<Utc>, Error> {
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|_| Error::new(Service::Learn, ErrorCode::InvalidResponse))
}

pub(crate) fn parse_optional_time(value: Option<&str>) -> Result<Option<DateTime<Utc>>, Error> {
    value.map(parse_required_time).transpose()
}

pub(crate) fn valid_selector(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= MAX_SELECTOR_LENGTH
        && !value.chars().any(char::is_control)
}
