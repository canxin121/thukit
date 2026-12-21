part of '../thukit.dart';

/// Opaque selector for a course from this Client's latest Learn directory.
class LearnCourseReference {
  const LearnCourseReference._(this._id);

  final String _id;
}

/// One course returned by the authenticated Learn course directory.
class LearnCourse {
  const LearnCourse({
    required this.reference,
    required this.title,
    this.code,
    this.instructor,
    this.semester,
  });

  final LearnCourseReference reference;
  final String title;
  final String? code;
  final String? instructor;
  final String? semester;
}

/// The current course directory and the semester label supplied by Learn.
class LearnCourseCatalog {
  LearnCourseCatalog(
      {required this.semester, required List<LearnCourse> courses})
      : courses = List.unmodifiable(courses);

  final String semester;
  final List<LearnCourse> courses;
}

/// One announcement associated with a Learn course.
class LearnAnnouncement {
  const LearnAnnouncement({
    required this.title,
    required this.publishedAt,
    required this.expired,
    this.courseId,
    this.announcementId,
    this.publisher,
    this.content,
    this.expiresAt,
    this.isRead,
    this.isImportant,
    this.isFavorited,
    this.attachmentName,
  });

  final String? courseId;
  final String? announcementId;
  final String title;
  final String? publisher;
  final String? content;

  /// A timezone-aware instant, normalized to UTC.
  final DateTime publishedAt;

  /// A timezone-aware instant, normalized to UTC, when provided by Learn.
  final DateTime? expiresAt;

  final bool? isRead;
  final bool? isImportant;
  final bool? isFavorited;
  final String? attachmentName;
  final bool expired;
}

/// Announcements for one selected course.
class LearnAnnouncements {
  LearnAnnouncements({required List<LearnAnnouncement> items})
      : items = List.unmodifiable(items);

  final List<LearnAnnouncement> items;
}

/// State normalized from Learn's assignment buckets.
enum LearnHomeworkState { pending, submitted, graded, unknown }

/// Opaque selector for an assignment in this Client's latest homework read.
class LearnHomeworkReference {
  const LearnHomeworkReference._(this._id);

  final String _id;
}

/// One assignment from a complete Learn homework response.
class LearnHomework {
  const LearnHomework({
    required this.reference,
    required this.title,
    required this.state,
    required this.dueAt,
    required this.detailAvailable,
    this.lateDueAt,
    this.submittedAt,
    this.gradedAt,
    this.grade,
    this.gradeLevel,
    this.gradeDisplay,
    this.graderName,
    this.gradeContent,
    this.isLateSubmission = false,
  });

  final LearnHomeworkReference reference;
  final String title;
  final LearnHomeworkState state;

  /// A timezone-aware deadline instant, normalized to UTC.
  final DateTime dueAt;

  /// A timezone-aware late deadline instant, normalized to UTC.
  final DateTime? lateDueAt;

  /// The submitted instant, normalized to UTC.
  final DateTime? submittedAt;

  /// The grading instant, normalized to UTC.
  final DateTime? gradedAt;

  final bool detailAvailable;

  /// Numeric score when Learn returned a numeric grade.
  final double? grade;

  /// Grade level label (e.g. `"A+"`, `"优秀"`, `"已阅"`) when present.
  final String? gradeLevel;

  /// Pre-formatted display label combining score and/or level.
  final String? gradeDisplay;

  /// Teacher/TA name who graded the assignment.
  final String? graderName;

  /// Teacher's grading comment.
  final String? gradeContent;

  /// Whether the submission was marked late.
  final bool isLateSubmission;
}

/// Course-level homework grade summary and itemized assignments.
class LearnHomeworkGradeReport {
  LearnHomeworkGradeReport({
    required this.totalCount,
    required this.gradedCount,
    required this.numericGradedCount,
    this.averageGrade,
    this.highestGrade,
    this.lowestGrade,
    required List<LearnHomework> items,
  }) : items = List.unmodifiable(items);

  final int totalCount;
  final int gradedCount;
  final int numericGradedCount;
  final double? averageGrade;
  final double? highestGrade;
  final double? lowestGrade;
  final List<LearnHomework> items;
}

/// All assignment buckets for one selected course.
class LearnHomeworkList {
  LearnHomeworkList({required List<LearnHomework> items})
      : items = List.unmodifiable(items);

  final List<LearnHomework> items;
}

/// One attachment entry in an assignment detail section.
enum LearnHomeworkAttachmentKind {
  assignment,
  answer,
  submitted,
  grade,
  unknown
}

class LearnHomeworkAttachment {
  const LearnHomeworkAttachment({
    required this.kind,
    required this.name,
    this.size,
  });

  final LearnHomeworkAttachmentKind kind;
  final String name;
  final String? size;
}

/// Assignment body fields and attachment metadata. Attachment URLs are not exposed.
class LearnHomeworkDetail {
  LearnHomeworkDetail({
    this.description,
    this.answerContent,
    this.submittedContent,
    this.grade,
    this.gradeLevel,
    this.gradeDisplay,
    this.graderName,
    this.gradeContent,
    this.gradedAt,
    required List<LearnHomeworkAttachment> attachments,
  }) : attachments = List.unmodifiable(attachments);

  final String? description;
  final String? answerContent;
  final String? submittedContent;
  final double? grade;
  final String? gradeLevel;
  final String? gradeDisplay;
  final String? graderName;
  final String? gradeContent;
  final DateTime? gradedAt;
  final List<LearnHomeworkAttachment> attachments;
}

/// Opaque selector for a file returned by this Client's latest file read.
class LearnCourseFileReference {
  const LearnCourseFileReference._(this._id);

  final String _id;
}

/// One file in the bounded Learn course-file list.
class LearnCourseFile {
  const LearnCourseFile({
    required this.reference,
    required this.title,
    required this.suggestedFilename,
    this.description,
    this.sizeLabel,
    this.uploadedAtLabel,
    this.fileType,
  });

  final LearnCourseFileReference reference;
  final String title;
  final String suggestedFilename;
  final String? description;
  final String? sizeLabel;

  /// Display text as supplied by Learn; no timezone is inferred.
  final String? uploadedAtLabel;

  final String? fileType;
}

/// Files returned for a course, with the source's completeness classification.
class LearnCourseFiles {
  LearnCourseFiles({
    required List<LearnCourseFile> items,
    required this.coverage,
  }) : items = List.unmodifiable(items);

  final List<LearnCourseFile> items;
  final ReadCoverage coverage;
}

/// One display label for a course-file category.
class LearnCourseFileCategory {
  const LearnCourseFileCategory({required this.title});

  final String title;
}

/// File categories displayed by the selected course.
class LearnCourseFileCategories {
  LearnCourseFileCategories({required List<LearnCourseFileCategory> items})
      : items = List.unmodifiable(items);

  final List<LearnCourseFileCategory> items;
}

/// One topic in a course's discussion list.
class LearnCourseDiscussion {
  const LearnCourseDiscussion({
    this.selector = '',
    required this.title,
    required this.publisher,
    required this.publishedAtLabel,
    required this.replyCount,
    this.lastReplyAtLabel,
  });

  /// Topic selector passed to [LearnClient.discussionDetail].
  final String selector;
  final String title;
  final String publisher;

  /// Display text as supplied by Learn; no timezone is inferred.
  final String publishedAtLabel;

  /// Display text as supplied by Learn; no timezone is inferred.
  final String? lastReplyAtLabel;

  final int replyCount;
}

/// One reply inside a Learn course discussion thread.
class LearnDiscussionReply {
  const LearnDiscussionReply({
    required this.selector,
    this.floor,
    required this.authorName,
    required this.publishedAt,
    required this.content,
  });

  final String selector;
  final int? floor;
  final String authorName;
  final String publishedAt;
  final String content;
}

/// Full detail and replies for one Learn course discussion topic.
class LearnDiscussionDetail {
  LearnDiscussionDetail({
    required this.courseId,
    required this.selector,
    required this.title,
    this.boardName,
    required this.authorName,
    required this.publishedAt,
    required this.content,
    required this.replyCount,
    required this.viewCount,
    required List<LearnDiscussionReply> replies,
  }) : replies = List.unmodifiable(replies);

  final String courseId;
  final String selector;
  final String title;
  final String? boardName;
  final String authorName;
  final String publishedAt;
  final String content;
  final int replyCount;
  final int viewCount;
  final List<LearnDiscussionReply> replies;
}

/// Course discussions and their bounded-read completeness.
class LearnCourseDiscussions {
  LearnCourseDiscussions({
    required List<LearnCourseDiscussion> items,
    required this.coverage,
  }) : items = List.unmodifiable(items);

  final List<LearnCourseDiscussion> items;
  final ReadCoverage coverage;
}

/// Confirmation that a selected course file was saved to the requested path.
class SavedLearnCourseFile {
  const SavedLearnCourseFile({required this.bytesWritten});

  final BigInt bytesWritten;
}

/// Read-only Learn operations backed by the same Rust Client and Runtime as Auth.
class LearnClient {
  LearnClient._(this._handle);

  final native.ClientHandle _handle;

  /// Returns the opaque handle for a live-SDK [LearnCourseReference] so
  /// authenticated WebView handoff can resolve the account-bound `wlkcid`
  /// inside Rust without exposing raw Learn identifiers to Flutter.
  ///
  /// Returns `null` for external test doubles implementing [LearnCourseReference].
  static String? courseWebViewToken(LearnCourseReference reference) {
    if (reference.runtimeType != LearnCourseReference) return null;
    final token = reference._id.trim();
    return token.isEmpty ? null : token;
  }

  /// Returns the opaque handle for a live-SDK [LearnHomeworkReference] so
  /// authenticated WebView handoff can resolve the account-bound `wlkcid`,
  /// `xszyid`, and `zyid` inside Rust.
  ///
  /// Returns `null` for external test doubles implementing [LearnHomeworkReference].
  static String? homeworkWebViewToken(LearnHomeworkReference reference) {
    if (reference.runtimeType != LearnHomeworkReference) return null;
    final token = reference._id.trim();
    return token.isEmpty ? null : token;
  }

  /// Reads the authenticated course directory. A successful new directory
  /// replaces its course references and invalidates dependent selectors.
  Future<ReadResult<LearnCourseCatalog>> courses({ReadPolicy? policy}) =>
      _sdkCall(
        () async => _learnCourseCatalogResult(
          policy == null
              ? await _handle.learnCourses()
              : await _handle.learnCoursesWithPolicy(
                  policy: _readPolicyDto(policy),
                ),
        ),
      );

  /// Reads announcements for a course from this Client's latest directory.
  Future<ReadResult<LearnAnnouncements>> announcements(
    LearnCourseReference course,
  ) =>
      _sdkCall(() async =>
          _learnAnnouncementsResult(await _handle.learnAnnouncements(
            courseReferenceId: course._id,
          )));

  /// Reads all assignment buckets for a course from the latest directory.
  /// A successful result replaces homework references from earlier reads.
  Future<ReadResult<LearnHomeworkList>> homework(
    LearnCourseReference course,
  ) =>
      _sdkCall(() async => _learnHomeworkListResult(
            await _handle.learnHomework(courseReferenceId: course._id),
          ));

  /// Reads detail for an assignment from this Client's latest homework result.
  Future<ReadResult<LearnHomeworkDetail>> homeworkDetail(
    LearnHomeworkReference homework,
  ) =>
      _sdkCall(() async => _learnHomeworkDetailResult(
            await _handle.learnHomeworkDetail(
              homeworkReferenceId: homework._id,
            ),
          ));

  /// Reads the course's homework grade summary and itemized assignments
  /// (numeric scores, grade levels, grader names, and teacher comments).
  Future<ReadResult<LearnHomeworkGradeReport>> homeworkGrades(
    LearnCourseReference course,
  ) =>
      _sdkCall(() async => _learnHomeworkGradeReportResult(
            await _handle.learnHomeworkGrades(courseReferenceId: course._id),
          ));

  /// Reads a bounded file list for a course from the latest directory.
  /// A successful result replaces prior file references.
  Future<ReadResult<LearnCourseFiles>> files(LearnCourseReference course) =>
      _sdkCall(() async => _learnCourseFilesResult(
            await _handle.learnFiles(courseReferenceId: course._id),
          ));

  /// Reads category labels for a course from the latest directory.
  Future<ReadResult<LearnCourseFileCategories>> fileCategories(
    LearnCourseReference course,
  ) =>
      _sdkCall(() async => _learnCourseFileCategoriesResult(
            await _handle.learnFileCategories(
              courseReferenceId: course._id,
            ),
          ));

  /// Reads the bounded live discussion list for a course.
  Future<ReadResult<LearnCourseDiscussions>> discussions(
    LearnCourseReference course,
  ) =>
      _sdkCall(() async => _learnCourseDiscussionsResult(
            await _handle.learnDiscussions(courseReferenceId: course._id),
          ));

  /// Reads one course discussion topic and its replies.
  ///
  /// [discussionSelector] matches [LearnCourseDiscussion.selector].
  Future<LearnDiscussionDetail> discussionDetail({
    required String courseId,
    required String discussionSelector,
  }) =>
      _sdkCall(() async {
        final dto = await _handle.learnDiscussionDetail(
          courseId: courseId,
          discussionSelector: discussionSelector,
        );
        return LearnDiscussionDetail(
          courseId: dto.courseId,
          selector: dto.selector,
          title: dto.title,
          boardName: dto.boardName,
          authorName: dto.authorName,
          publishedAt: dto.publishedAt,
          content: dto.content,
          replyCount: dto.replyCount,
          viewCount: dto.viewCount,
          replies: dto.replies
              .map(
                (r) => LearnDiscussionReply(
                  selector: r.selector,
                  floor: r.floor,
                  authorName: r.authorName,
                  publishedAt: r.publishedAt,
                  content: r.content,
                ),
              )
              .toList(growable: false),
        );
      });

  /// Saves a file from this Client's current file list to an explicitly
  /// selected destination. Rust validates the path and will not overwrite.
  Future<SavedLearnCourseFile> saveFile({
    required LearnCourseFileReference file,
    required String destinationPath,
  }) =>
      _sdkCall(() async {
        final result = await _handle.learnSaveFile(
          fileReferenceId: file._id,
          destinationPath: destinationPath,
        );
        return SavedLearnCourseFile(bytesWritten: result.bytesWritten);
      });

  /// Marks a Learn course announcement as read.
  Future<LearnAnnouncementReadReceipt> markAnnouncementRead({
    required String courseId,
    required String announcementId,
  }) =>
      _sdkCall(() async {
        final dto = await _handle.learnMarkAnnouncementRead(
          courseId: courseId,
          announcementId: announcementId,
        );
        return LearnAnnouncementReadReceipt(
          courseId: dto.courseId,
          announcementId: dto.announcementId,
        );
      });

  /// Favorites or unfavorites a Learn course announcement.
  Future<bool> setAnnouncementFavorite({
    required String announcementId,
    required bool favorited,
  }) =>
      _sdkCall(
        () => _handle.learnSetAnnouncementFavorite(
          announcementId: announcementId,
          favorited: favorited,
        ),
      );

  /// Loads structured Learn announcement detail (parsed blocks, inline image
  /// selectors, attachment metadata, read state).
  Future<Map<String, dynamic>> announcementDetail({
    required String courseId,
    required String announcementId,
    String? fallbackBodyHtml,
    String? fallbackAttachmentName,
  }) async {
    final raw = await _sdkCall(
      () => _handle.learnAnnouncementDetailJson(
        courseId: courseId,
        announcementId: announcementId,
        fallbackBodyHtml: fallbackBodyHtml,
        fallbackAttachmentName: fallbackAttachmentName,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Resolves and downloads a Learn announcement's attachment to [savePath].
  Future<LearnAttachmentDownload> downloadAnnouncementAttachment({
    required String courseId,
    required String announcementId,
    required String savePath,
  }) =>
      _sdkCall(() async {
        final dto = await _handle.learnDownloadAnnouncementAttachment(
          courseId: courseId,
          announcementId: announcementId,
          savePath: savePath,
        );
        return LearnAttachmentDownload(
          courseId: dto.courseId,
          announcementId: dto.announcementId,
          fileName: dto.fileName,
          savePath: dto.savePath,
          bytesWritten: dto.bytesWritten,
          generatedAt: dto.generatedAt,
          source: dto.source,
          status: dto.status,
        );
      });

  /// Builds an RFC 5545 `.ics` calendar from Learn event inputs.
  Future<String> buildIcsCalendar({
    required String calendarName,
    required List<LearnIcsEventInput> events,
  }) =>
      _sdkCall(
        () => _handle.learnBuildIcsCalendar(
          calendarName: calendarName,
          eventsJson: jsonEncode(events.map((e) => e.toJson()).toList()),
        ),
      );
}

/// Result of downloading a verified Learn announcement attachment to disk.
class LearnAttachmentDownload {
  const LearnAttachmentDownload({
    required this.courseId,
    required this.announcementId,
    required this.fileName,
    required this.savePath,
    required this.bytesWritten,
    required this.generatedAt,
    required this.source,
    required this.status,
  });

  final String courseId;
  final String announcementId;
  final String fileName;
  final String savePath;
  final BigInt bytesWritten;
  final String generatedAt;
  final String source;
  final String status;
}

/// Confirmed receipt for marking a Learn announcement read.
class LearnAnnouncementReadReceipt {
  const LearnAnnouncementReadReceipt({
    required this.courseId,
    required this.announcementId,
  });

  final String courseId;
  final String announcementId;
}

/// Confirmed receipt for a Learn JSON write operation.
class LearnWriteReceipt {
  const LearnWriteReceipt({this.objectId});

  final String? objectId;
}

/// Input event descriptor for [LearnClient.buildIcsCalendar].
class LearnIcsEventInput {
  const LearnIcsEventInput({
    required this.uid,
    required this.summary,
    required this.startIso,
    this.endIso,
    this.location,
    this.description,
    this.reminderMinutesBefore,
  });

  final String uid;
  final String summary;
  final String startIso;
  final String? endIso;
  final String? location;
  final String? description;
  final int? reminderMinutesBefore;

  Map<String, dynamic> toJson() => {
        'uid': uid,
        'summary': summary,
        'start_iso': startIso,
        if (endIso != null) 'end_iso': endIso,
        if (location != null) 'location': location,
        if (description != null) 'description': description,
        if (reminderMinutesBefore != null)
          'reminder_minutes_before': reminderMinutesBefore,
      };
}

ReadResult<LearnCourseCatalog> _learnCourseCatalogResult(
  native.LearnCourseCatalogResultDto value,
) =>
    ReadResult(
      data: LearnCourseCatalog(
        semester: value.data.semester,
        courses: value.data.courses
            .map(
              (course) => LearnCourse(
                reference: LearnCourseReference._(course.referenceId),
                title: course.title,
                code: course.code,
                instructor: course.instructor,
                semester: course.semester,
              ),
            )
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<LearnAnnouncements> _learnAnnouncementsResult(
  native.LearnAnnouncementsResultDto value,
) =>
    ReadResult(
      data: LearnAnnouncements(
        items: value.data.items
            .map(
              (announcement) => LearnAnnouncement(
                courseId: announcement.courseId,
                announcementId: announcement.announcementId,
                title: announcement.title,
                publisher: announcement.publisher,
                content: announcement.content,
                publishedAt: _learnUtc(announcement.publishedAtUtc),
                expiresAt: announcement.expiresAtUtc == null
                    ? null
                    : _learnUtc(announcement.expiresAtUtc!),
                isRead: announcement.read,
                isImportant: announcement.important,
                isFavorited: announcement.favorited,
                attachmentName: announcement.attachmentName,
                expired: announcement.expired,
              ),
            )
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

LearnHomework _learnHomeworkItem(native.LearnHomeworkDto homework) =>
    LearnHomework(
      reference: LearnHomeworkReference._(homework.referenceId),
      title: homework.title,
      state: _learnHomeworkState(homework.state),
      dueAt: _learnUtc(homework.dueAtUtc),
      lateDueAt: homework.lateDueAtUtc == null
          ? null
          : _learnUtc(homework.lateDueAtUtc!),
      submittedAt: homework.submittedAtUtc == null
          ? null
          : _learnUtc(homework.submittedAtUtc!),
      gradedAt: homework.gradedAtUtc == null
          ? null
          : _learnUtc(homework.gradedAtUtc!),
      detailAvailable: homework.detailAvailable,
      grade: homework.grade,
      gradeLevel: homework.gradeLevel,
      gradeDisplay: homework.gradeDisplay,
      graderName: homework.graderName,
      gradeContent: homework.gradeContent,
      isLateSubmission: homework.isLateSubmission,
    );

ReadResult<LearnHomeworkList> _learnHomeworkListResult(
  native.LearnHomeworkListResultDto value,
) =>
    ReadResult(
      data: LearnHomeworkList(
        items: value.data.items
            .map(_learnHomeworkItem)
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<LearnHomeworkGradeReport> _learnHomeworkGradeReportResult(
  native.LearnHomeworkGradeReportResultDto value,
) =>
    ReadResult(
      data: LearnHomeworkGradeReport(
        totalCount: value.data.totalCount,
        gradedCount: value.data.gradedCount,
        numericGradedCount: value.data.numericGradedCount,
        averageGrade: value.data.averageGrade,
        highestGrade: value.data.highestGrade,
        lowestGrade: value.data.lowestGrade,
        items: value.data.items
            .map(_learnHomeworkItem)
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<LearnHomeworkDetail> _learnHomeworkDetailResult(
  native.LearnHomeworkDetailResultDto value,
) =>
    ReadResult(
      data: LearnHomeworkDetail(
        description: value.data.description,
        answerContent: value.data.answerContent,
        submittedContent: value.data.submittedContent,
        grade: value.data.grade,
        gradeLevel: value.data.gradeLevel,
        gradeDisplay: value.data.gradeDisplay,
        graderName: value.data.graderName,
        gradeContent: value.data.gradeContent,
        gradedAt: value.data.gradedAtUtc == null
            ? null
            : _learnUtc(value.data.gradedAtUtc!),
        attachments: value.data.attachments
            .map(
              (attachment) => LearnHomeworkAttachment(
                kind: _learnHomeworkAttachmentKind(attachment.kind),
                name: attachment.name,
                size: attachment.size,
              ),
            )
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<LearnCourseFiles> _learnCourseFilesResult(
  native.LearnCourseFilesResultDto value,
) =>
    ReadResult(
      data: LearnCourseFiles(
        items: value.data.items
            .map(
              (file) => LearnCourseFile(
                reference: LearnCourseFileReference._(file.referenceId),
                title: file.title,
                suggestedFilename: file.suggestedFilename,
                description: file.description,
                sizeLabel: file.sizeLabel,
                uploadedAtLabel: file.uploadedAtLabel,
                fileType: file.fileType,
              ),
            )
            .toList(growable: false),
        coverage: _readCoverage(value.data.coverage),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<LearnCourseFileCategories> _learnCourseFileCategoriesResult(
  native.LearnCourseFileCategoriesResultDto value,
) =>
    ReadResult(
      data: LearnCourseFileCategories(
        items: value.data.items
            .map((item) => LearnCourseFileCategory(title: item.title))
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<LearnCourseDiscussions> _learnCourseDiscussionsResult(
  native.LearnCourseDiscussionsResultDto value,
) =>
    ReadResult(
      data: LearnCourseDiscussions(
        items: value.data.items
            .map(
              (discussion) => LearnCourseDiscussion(
                selector: discussion.selector,
                title: discussion.title,
                publisher: discussion.publisher,
                publishedAtLabel: discussion.publishedAtLabel,
                lastReplyAtLabel: discussion.lastReplyAtLabel,
                replyCount: discussion.replyCount,
              ),
            )
            .toList(growable: false),
        coverage: _readCoverage(value.data.coverage),
      ),
      metadata: _readMetadata(value.metadata),
    );

DateTime _learnUtc(String value) => DateTime.parse(value).toUtc();

LearnHomeworkState _learnHomeworkState(native.LearnHomeworkStateDto value) =>
    switch (value) {
      native.LearnHomeworkStateDto.pending => LearnHomeworkState.pending,
      native.LearnHomeworkStateDto.submitted => LearnHomeworkState.submitted,
      native.LearnHomeworkStateDto.graded => LearnHomeworkState.graded,
      native.LearnHomeworkStateDto.unknown => LearnHomeworkState.unknown,
    };

LearnHomeworkAttachmentKind _learnHomeworkAttachmentKind(
  native.LearnHomeworkAttachmentKindDto value,
) =>
    switch (value) {
      native.LearnHomeworkAttachmentKindDto.assignment =>
        LearnHomeworkAttachmentKind.assignment,
      native.LearnHomeworkAttachmentKindDto.answer =>
        LearnHomeworkAttachmentKind.answer,
      native.LearnHomeworkAttachmentKindDto.submitted =>
        LearnHomeworkAttachmentKind.submitted,
      native.LearnHomeworkAttachmentKindDto.grade =>
        LearnHomeworkAttachmentKind.grade,
      native.LearnHomeworkAttachmentKindDto.unknown =>
        LearnHomeworkAttachmentKind.unknown,
    };
