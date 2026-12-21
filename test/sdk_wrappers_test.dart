import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:thukit/src/rust/sdk_api.dart' as native;
import 'package:thukit/thukit.dart';

native.ReadMetadataDto _sampleMetadata({
  native.ReadSourceDto source = native.ReadSourceDto.live,
  native.CacheFreshnessDto freshness = native.CacheFreshnessDto.notApplicable,
  native.ReadCoverageDto coverage = native.ReadCoverageDto.complete,
}) =>
    native.ReadMetadataDto(
      source: source,
      freshness: freshness,
      observedAtUtc: '2026-12-17T08:00:00.000Z',
      coverage: coverage,
    );

/// Minimal fake [native.ClientHandle] recording calls and returning
/// deterministic DTOs / JSON payloads without touching FFI or network.
class _FakeClientHandle implements native.ClientHandle {
  final Map<String, Object?> lastCall = <String, Object?>{};
  native.SdkErrorDto? nextError;

  T _maybeThrow<T>(T value) {
    final err = nextError;
    if (err != null) {
      nextError = null;
      throw err;
    }
    return value;
  }

  @override
  Future<String> prepareWebviewSessionJson({required String targetUrl}) async {
    lastCall['method'] = 'prepareWebviewSessionJson';
    lastCall['targetUrl'] = targetUrl;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'targetUrl': targetUrl,
      'authenticated': true,
      'cookies': <Map<String, dynamic>>[
        <String, dynamic>{
          'name': 'session',
          'value': 'redacted',
          'domain': 'learn.tsinghua.edu.cn',
          'path': '/',
          'secure': true,
          'httpOnly': true,
        },
      ],
      'note': null,
    }));
  }

  @override
  Future<String> scheduleWorkspaceJson() async {
    lastCall['method'] = 'scheduleWorkspaceJson';
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'schedule': <String, dynamic>{
        'semester': '2026-2027-1',
        'first_day': '2026-09-14',
        'events': <Map<String, dynamic>>[
          <String, dynamic>{'id': 'ev-1', 'title': 'Algorithms'},
        ],
      },
      'courses': <Map<String, dynamic>>[
        <String, dynamic>{'course_id': 'c-101', 'title': 'Algorithms'},
      ],
      'links': <dynamic>[],
      'removed_events': <dynamic>[],
      'conflict_ids': <dynamic>[],
    }));
  }

  @override
  Future<String> scheduleSaveEventJson({required String editJson}) async {
    lastCall['method'] = 'scheduleSaveEventJson';
    lastCall['editJson'] = editJson;
    final decoded = jsonDecode(editJson) as Map<String, dynamic>;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'schedule': <String, dynamic>{
        'semester': '2026-2027-1',
        'events': <Map<String, dynamic>>[
          <String, dynamic>{'id': 'local:test-1', 'title': decoded['title']},
        ],
      },
      'courses': <dynamic>[],
      'links': <dynamic>[],
      'removed_events': <dynamic>[],
      'conflict_ids': <dynamic>[],
    }));
  }

  @override
  Future<String> scheduleChangeEventJson({
    required String eventId,
    required String scope,
    required String action,
  }) async {
    lastCall['method'] = 'scheduleChangeEventJson';
    lastCall['eventId'] = eventId;
    lastCall['scope'] = scope;
    lastCall['action'] = action;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'schedule': <String, dynamic>{
        'semester': '2026-2027-1',
        'events': <dynamic>[],
      },
      'courses': <dynamic>[],
      'links': <dynamic>[],
      'removed_events': <dynamic>[],
      'conflict_ids': <dynamic>[],
    }));
  }

  @override
  Future<String> scheduleLinkCourseJson({
    required String eventId,
    String? courseId,
    required bool automatic,
  }) async {
    lastCall['method'] = 'scheduleLinkCourseJson';
    lastCall['eventId'] = eventId;
    lastCall['courseId'] = courseId;
    lastCall['automatic'] = automatic;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'schedule': <String, dynamic>{'semester': '2026-2027-1', 'events': <dynamic>[]},
      'courses': <dynamic>[],
      'links': <Map<String, dynamic>>[
        <String, dynamic>{
          'event_id': eventId,
          'course_id': courseId,
          'method': automatic ? 'auto_title' : 'manual',
        },
      ],
      'removed_events': <dynamic>[],
      'conflict_ids': <dynamic>[],
    }));
  }

  @override
  Future<native.GradeReportResultDto> registrarGrades() async {
    lastCall['method'] = 'registrarGrades';
    return _maybeThrow(native.GradeReportResultDto(
      data: native.GradeReportDto(
        stage: native.AcademicStageDto.graduate,
        kind: native.GradeReportKindDto.firstDegree,
        courses: <native.CourseGradeDto>[
          const native.CourseGradeDto(
            courseName: 'Distributed Systems',
            credit: 3.0,
            grade: 'A',
            gradePoint: 4.0,
            oldGradePoint: 4.0,
            semester: '2026-2027-1',
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.GradeReportResultDto> registrarGradesBySource({
    required native.GradeSourceDto source,
  }) async {
    lastCall['method'] = 'registrarGradesBySource';
    lastCall['source'] = source;
    return _maybeThrow(native.GradeReportResultDto(
      data: native.GradeReportDto(
        stage: native.AcademicStageDto.graduate,
        kind: null,
        courses: <native.CourseGradeDto>[
          const native.CourseGradeDto(
            courseName: 'Advanced Algorithm Design',
            credit: 3.0,
            grade: 'A-',
            gradePoint: 3.7,
            oldGradePoint: 3.7,
            semester: '2026-2027-1',
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.ExamReportResultDto> registrarExams() async {
    lastCall['method'] = 'registrarExams';
    return _maybeThrow(native.ExamReportResultDto(
      data: const native.ExamReportDto(
        stage: native.AcademicStageDto.undergraduate,
        exams: <native.ExamDto>[
          native.ExamDto(
            courseCode: '30240184',
            courseSequence: '0',
            courseName: 'Operating Systems',
            month: 1,
            day: 12,
            weekday: native.ExamWeekdayDto.tuesday,
            scheduleLabel: '08:00-10:00',
            location: 'Six Teach 6A101',
            department: 'CS',
            category: 'final',
            instructor: 'Prof. Chen',
            headcount: 120,
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.LearnCourseCatalogResultDto> learnCourses() async {
    lastCall['method'] = 'learnCourses';
    return _maybeThrow(native.LearnCourseCatalogResultDto(
      data: const native.LearnCourseCatalogDto(
        semester: '2026-2027-1',
        courses: <native.LearnCourseDto>[
          native.LearnCourseDto(
            referenceId: 'course-ref-1',
            code: '80240013',
            title: 'Machine Learning',
            instructor: 'Dr. Zhang',
            semester: '2026-2027-1',
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.LearnAnnouncementsResultDto> learnAnnouncements({
    required String courseReferenceId,
  }) async {
    lastCall['method'] = 'learnAnnouncements';
    lastCall['courseReferenceId'] = courseReferenceId;
    return _maybeThrow(native.LearnAnnouncementsResultDto(
      data: const native.LearnAnnouncementsDto(
        items: <native.LearnAnnouncementDto>[
          native.LearnAnnouncementDto(
            courseId: '2026-2027-1-1001',
            announcementId: 'ann-9001',
            title: 'Midterm Syllabus',
            publisher: 'TA',
            content: 'Covers chapters 1-5.',
            publishedAtUtc: '2026-10-15T04:30:00.000Z',
            expiresAtUtc: '2026-12-31T15:59:59.000Z',
            read: true,
            important: true,
            favorited: false,
            attachmentName: 'syllabus.pdf',
            expired: false,
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<String> learnAnnouncementDetailJson({
    required String courseId,
    required String announcementId,
    String? fallbackBodyHtml,
    String? fallbackAttachmentName,
  }) async {
    lastCall['method'] = 'learnAnnouncementDetailJson';
    lastCall['courseId'] = courseId;
    lastCall['announcementId'] = announcementId;
    lastCall['fallbackBodyHtml'] = fallbackBodyHtml;
    lastCall['fallbackAttachmentName'] = fallbackAttachmentName;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'course_id': courseId,
      'announcement_id': announcementId,
      'blocks': <Map<String, dynamic>>[
        <String, dynamic>{
          'kind': 'paragraph',
          'spans': <Map<String, dynamic>>[
            <String, dynamic>{'kind': 'text', 'text': 'Please review syllabus.'},
          ],
        },
      ],
      'attachment': <String, dynamic>{'name': 'syllabus.pdf'},
      'marked_read': true,
    }));
  }

  @override
  Future<native.LearnAttachmentDownloadDto> learnDownloadAnnouncementAttachment({
    required String courseId,
    required String announcementId,
    required String savePath,
  }) async {
    lastCall['method'] = 'learnDownloadAnnouncementAttachment';
    lastCall['courseId'] = courseId;
    lastCall['announcementId'] = announcementId;
    lastCall['savePath'] = savePath;
    return _maybeThrow(native.LearnAttachmentDownloadDto(
      courseId: courseId,
      announcementId: announcementId,
      fileName: 'syllabus.pdf',
      savePath: savePath,
      bytesWritten: BigInt.from(4096),
      generatedAt: '2026-12-17T08:00:00Z',
      source: 'live',
      status: 'ready',
    ));
  }

  @override
  Future<native.InvoiceListResultDto> invoiceListResult({required int page}) async {
    lastCall['method'] = 'invoiceListResult';
    lastCall['page'] = page;
    return _maybeThrow(native.InvoiceListResultDto(
      data: native.InvoiceListDataDto(
        total: BigInt.from(1),
        records: <native.InvoiceRecordDto>[
          native.InvoiceRecordDto(
            businessNo: 'BIZ-001',
            title: 'Tuition Receipt',
            issuerDepartment: 'Finance Office',
            paymentItem: 'Tuition',
            invoiceNo: 'INV-2026001',
            issuedOn: '2026-09-01',
            note: '',
            kind: 'pdf',
            reimbursable: true,
            redLetter: false,
            billAmountCents: 500000,
            invoiceAmountCents: 500000,
            taxAmountCents: 0,
            referenceId: 'inv-ref-1',
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.InvoiceDocumentResultDto> invoiceDocumentResult({
    required String referenceId,
  }) async {
    lastCall['method'] = 'invoiceDocumentResult';
    lastCall['referenceId'] = referenceId;
    return _maybeThrow(native.InvoiceDocumentResultDto(
      data: native.InvoiceDocumentDataDto(
        bytes: Uint8List.fromList(<int>[0x25, 0x50, 0x44, 0x46]),
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.InvoiceDocumentDownloadDto> invoiceDownloadDocument({
    required String referenceId,
    required String savePath,
  }) async {
    lastCall['method'] = 'invoiceDownloadDocument';
    lastCall['referenceId'] = referenceId;
    lastCall['savePath'] = savePath;
    return _maybeThrow(native.InvoiceDocumentDownloadDto(
      fileName: 'invoice.pdf',
      savePath: savePath,
      bytesWritten: BigInt.from(39426),
      generatedAt: '2026-12-17T08:00:00Z',
      source: 'live',
      status: 'ready',
    ));
  }

  @override
  Future<String> discoverLibRenewLoansJson({required List<String> loanIds}) async {
    lastCall['method'] = 'discoverLibRenewLoansJson';
    lastCall['loanIds'] = loanIds;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'renewed': loanIds,
      'failed': <dynamic>[],
    }));
  }

  @override
  Future<String> discoverLibCancelHoldJson({required String requestId}) async {
    lastCall['method'] = 'discoverLibCancelHoldJson';
    lastCall['requestId'] = requestId;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'request_id': requestId,
      'cancelled': true,
    }));
  }

  @override
  Future<native.AuthStatusDto> sendServiceSecondFactorCode({
    required native.SecondFactorMethodDto method,
  }) async {
    lastCall['method'] = 'sendServiceSecondFactorCode';
    lastCall['secondFactorMethod'] = method;
    return _maybeThrow(const native.AuthStatusDto(
      identity: native.AccountStatusDto(
        state: native.AccountStateDto.authenticated,
        username: '2024210001',
      ),
      selfService: native.AccountStatusDto(
        state: native.AccountStateDto.signedOut,
      ),
    ));
  }

  @override
  Future<native.AuthStatusDto> completeServiceSecondFactor({
    required native.SecondFactorMethodDto method,
    required String verificationCode,
  }) async {
    lastCall['method'] = 'completeServiceSecondFactor';
    lastCall['secondFactorMethod'] = method;
    lastCall['verificationCode'] = verificationCode;
    return _maybeThrow(const native.AuthStatusDto(
      identity: native.AccountStatusDto(
        state: native.AccountStateDto.authenticated,
        username: '2024210001',
      ),
      selfService: native.AccountStatusDto(
        state: native.AccountStateDto.signedOut,
      ),
    ));
  }

  native.CacheTtlConfigDto _cacheTtlConfig = const native.CacheTtlConfigDto();

  @override
  Future<native.CacheTtlConfigDto> getCacheTtlConfig() async {
    lastCall['method'] = 'getCacheTtlConfig';
    return _cacheTtlConfig;
  }

  @override
  Future<native.CacheTtlConfigDto> setCacheTtlConfig({
    required native.CacheTtlConfigDto config,
  }) async {
    lastCall['method'] = 'setCacheTtlConfig';
    lastCall['config'] = config;
    _cacheTtlConfig = config;
    return _cacheTtlConfig;
  }

  @override
  Future<String> setSemester({required String semester}) async {
    lastCall['method'] = 'setSemester';
    lastCall['semester'] = semester;
    return _maybeThrow(semester.trim().toLowerCase() == 'auto' ? 'auto' : semester.trim());
  }

  @override
  Future<native.AcademicStageDto> setAcademicStage({
    required native.AcademicStageDto stage,
  }) async {
    lastCall['method'] = 'setAcademicStage';
    lastCall['stage'] = stage;
    return _maybeThrow(stage);
  }

  @override
  Future<native.LibraryDirectoryResultDto> libraryDirectory() async {
    lastCall['method'] = 'libraryDirectory';
    return _maybeThrow(native.LibraryDirectoryResultDto(
      data: native.LibraryDirectoryDto(
        libraries: <native.LibraryPlaceDto>[
          native.LibraryPlaceDto(
            referenceId: 'lib-ref-1',
            name: 'Main Library North',
            englishName: 'North Library',
            isValid: true,
            totalSeats: BigInt.from(500),
            availableSeats: BigInt.from(120),
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.LibraryFloorsResultDto> libraryFloors({
    required String libraryReferenceId,
  }) async {
    lastCall['method'] = 'libraryFloors';
    lastCall['libraryReferenceId'] = libraryReferenceId;
    return _maybeThrow(native.LibraryFloorsResultDto(
      data: native.LibraryFloorsDto(
        items: <native.LibraryFloorDto>[
          native.LibraryFloorDto(
            referenceId: 'floor-ref-2',
            name: '2F',
            isValid: true,
            totalSeats: BigInt.from(180),
            availableSeats: BigInt.from(42),
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<native.LibraryReservationsResultDto> libraryReservations() async {
    lastCall['method'] = 'libraryReservations';
    return _maybeThrow(native.LibraryReservationsResultDto(
      data: const native.LibraryReservationsDto(
        reservations: <native.LibraryReservationDto>[
          native.LibraryReservationDto(
            referenceId: 'res-ref-1',
            position: '2F-A12',
            time: '08:00-12:00',
            status: 'active',
          ),
        ],
      ),
      metadata: _sampleMetadata(),
    ));
  }

  @override
  Future<String> cloudServerInfoJson({
    String? authMode,
    String? authToken,
  }) async {
    lastCall['method'] = 'cloudServerInfoJson';
    lastCall['authMode'] = authMode;
    lastCall['authToken'] = authToken;
    return _maybeThrow(jsonEncode(<String, dynamic>{'version': '11.0.5'}));
  }

  @override
  Future<String> cloudReposJson({
    String? authMode,
    String? authToken,
  }) async {
    lastCall['method'] = 'cloudReposJson';
    lastCall['authMode'] = authMode;
    lastCall['authToken'] = authToken;
    return _maybeThrow(jsonEncode(<Map<String, dynamic>>[
      <String, dynamic>{'id': 'repo-1', 'name': 'My Library'},
    ]));
  }

  @override
  Future<String> cloudListDirJson({
    required String repoId,
    required String path,
    String? authMode,
    String? authToken,
  }) async {
    lastCall['method'] = 'cloudListDirJson';
    lastCall['repoId'] = repoId;
    lastCall['path'] = path;
    lastCall['authMode'] = authMode;
    lastCall['authToken'] = authToken;
    return _maybeThrow(jsonEncode(<Map<String, dynamic>>[
      <String, dynamic>{'name': 'notes.md', 'type': 'file'},
    ]));
  }

  @override
  Future<String> cloudSearchFilesJson({
    required String query,
    String? repoId,
    int? page,
    int? perPage,
    String? authMode,
    String? authToken,
  }) async {
    lastCall['method'] = 'cloudSearchFilesJson';
    lastCall['query'] = query;
    lastCall['repoId'] = repoId;
    lastCall['page'] = page;
    lastCall['perPage'] = perPage;
    lastCall['authMode'] = authMode;
    lastCall['authToken'] = authToken;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'total': 1,
      'results': <Map<String, dynamic>>[
        <String, dynamic>{'name': 'notes.md'},
      ],
    }));
  }

  @override
  Future<String> mailFoldersJson({required String sid}) async {
    lastCall['method'] = 'mailFoldersJson';
    lastCall['sid'] = sid;
    return _maybeThrow(jsonEncode(<Map<String, dynamic>>[
      <String, dynamic>{'id': 1, 'name': 'INBOX'},
    ]));
  }

  @override
  Future<String> mailMessagesJson({
    required String sid,
    required dynamic folderId,
    required int start,
    required int limit,
  }) async {
    lastCall['method'] = 'mailMessagesJson';
    lastCall['sid'] = sid;
    lastCall['folderId'] = folderId;
    lastCall['start'] = start;
    lastCall['limit'] = limit;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'total': 2,
      'items': <Map<String, dynamic>>[
        <String, dynamic>{'mid': 'm-1', 'subject': 'Welcome'},
      ],
    }));
  }

  @override
  Future<String> mailReadMessageJson({
    required String sid,
    required String messageId,
    required bool markRead,
  }) async {
    lastCall['method'] = 'mailReadMessageJson';
    lastCall['sid'] = sid;
    lastCall['messageId'] = messageId;
    lastCall['markRead'] = markRead;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'mid': messageId,
      'subject': 'Welcome',
      'body': 'Hello world',
    }));
  }

  @override
  Future<String> mailUserAttrsJson({required String sid}) async {
    lastCall['method'] = 'mailUserAttrsJson';
    lastCall['sid'] = sid;
    return _maybeThrow(jsonEncode(<String, dynamic>{
      'email': 'student@mails.tsinghua.edu.cn',
    }));
  }

  @override
  Future<native.DailyOverviewResultDto> overviewDay({
    required String date,
    required native.ReadPolicyDto policy,
  }) async {
    lastCall['method'] = 'overviewDay';
    lastCall['date'] = date;
    lastCall['policy'] = policy;
    return _maybeThrow(native.DailyOverviewResultDto(
      data: native.DailyOverviewDto(
        date: date,
        semester: '2026-2027-1',
        courseCount: 4,
        pendingTodoCount: 2,
        completedTodoCount: 5,
        todaySchedule: const <native.OverviewScheduleDto>[
          native.OverviewScheduleDto(
            title: 'Machine Learning',
            kind: native.OverviewScheduleKindDto.course,
            startsAtUtc: '2026-12-17T00:00:00.000Z',
            endsAtUtc: '2026-12-17T01:35:00.000Z',
            allDay: false,
            location: 'FIT 1-312',
          ),
        ],
        upcomingTodos: const <native.OverviewTodoDto>[
          native.OverviewTodoDto(
            title: 'Lab 4 Report',
            dueAtUtc: '2026-12-20T15:59:00.000Z',
          ),
        ],
        nextSchedule: const native.OverviewScheduleDto(
          title: 'Machine Learning',
          kind: native.OverviewScheduleKindDto.course,
          startsAtUtc: '2026-12-17T00:00:00.000Z',
          endsAtUtc: '2026-12-17T01:35:00.000Z',
          allDay: false,
          location: 'FIT 1-312',
        ),
        sectionFailures: const native.OverviewSectionFailuresDto(courses: false, schedule: false, todos: false, services: false, updates: false),
      ),
      metadata: _sampleMetadata(
        source: native.ReadSourceDto.memoryCache,
        freshness: native.CacheFreshnessDto.fresh,
      ),
    ));
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('Unexpected call: ${invocation.memberName}');
}

class _ExternalCourseRef implements LearnCourseReference {
  const _ExternalCourseRef();
}

class _ExternalHomeworkRef implements LearnHomeworkReference {
  const _ExternalHomeworkRef();
}

void main() {
  late _FakeClientHandle fake;
  late ThuKitClient client;

  setUp(() {
    fake = _FakeClientHandle();
    client = ThuKitClient.forTesting(fake);
  });

  group('WebViewClient', () {
    test('prepareSession forwards targetUrl and decodes camelCase handoff JSON', () async {
      final result = await client.webview.prepareSession(
        targetUrl: 'https://learn.tsinghua.edu.cn',
      );
      expect(fake.lastCall['method'], 'prepareWebviewSessionJson');
      expect(fake.lastCall['targetUrl'], 'https://learn.tsinghua.edu.cn');
      expect(result['targetUrl'], 'https://learn.tsinghua.edu.cn');
      expect(result['authenticated'], isTrue);
      expect(result['cookies'], isA<List<dynamic>>());
    });

    test('translates native SdkErrorDto into ThuKitException', () async {
      fake.nextError = native.SdkErrorDto(
        service: 'webview',
        code: 'invalid_input',
        retryAfterMs: BigInt.from(1500),
        diagnosticId: 'diag-123',
      );
      await expectLater(
        () => client.webview.prepareSession(targetUrl: 'https://evil.example'),
        throwsA(
          isA<ThuKitException>()
              .having((e) => e.service, 'service', 'webview')
              .having((e) => e.code, 'code', 'invalid_input')
              .having((e) => e.retryAfterMs, 'retryAfterMs', BigInt.from(1500))
              .having((e) => e.diagnosticId, 'diagnosticId', 'diag-123'),
        ),
      );
    });
  });

  group('RegistrarClient', () {
    test('scheduleWorkspace decodes schedule, courses, and links', () async {
      final ws = await client.registrar.scheduleWorkspace();
      expect(fake.lastCall['method'], 'scheduleWorkspaceJson');
      expect((ws['schedule'] as Map<String, dynamic>)['semester'], '2026-2027-1');
      expect((ws['courses'] as List<dynamic>).length, 1);
    });

    test('saveScheduleEvent encodes edit map and decodes updated workspace', () async {
      final ws = await client.registrar.saveScheduleEvent(<String, dynamic>{
        'scope': 'single',
        'title': '__thukit_test__',
        'starts_at': '2026-09-14T08:00:00+08:00',
        'ends_at': '2026-09-14T09:35:00+08:00',
      });
      expect(fake.lastCall['method'], 'scheduleSaveEventJson');
      final sent = jsonDecode(fake.lastCall['editJson'] as String) as Map<String, dynamic>;
      expect(sent['title'], '__thukit_test__');
      final events = (ws['schedule'] as Map<String, dynamic>)['events'] as List<dynamic>;
      expect((events.first as Map<String, dynamic>)['title'], '__thukit_test__');
    });

    test('changeScheduleEvent forwards eventId, scope, and action', () async {
      final ws = await client.registrar.changeScheduleEvent(
        eventId: 'local:test-1',
        scope: 'single',
        action: 'delete',
      );
      expect(fake.lastCall['method'], 'scheduleChangeEventJson');
      expect(fake.lastCall['eventId'], 'local:test-1');
      expect(fake.lastCall['scope'], 'single');
      expect(fake.lastCall['action'], 'delete');
      expect((ws['schedule'] as Map<String, dynamic>)['events'], isEmpty);
    });

    test('linkScheduleCourse forwards eventId, courseId, and automatic', () async {
      final ws = await client.registrar.linkScheduleCourse(
        eventId: 'local:test-1',
        courseId: 'c-101',
        automatic: false,
      );
      expect(fake.lastCall['method'], 'scheduleLinkCourseJson');
      expect(fake.lastCall['eventId'], 'local:test-1');
      expect(fake.lastCall['courseId'], 'c-101');
      expect(fake.lastCall['automatic'], isFalse);
      final links = ws['links'] as List<dynamic>;
      expect((links.first as Map<String, dynamic>)['method'], 'manual');
    });

    test('grades maps GradeReport and CourseGrade DTOs', () async {
      final res = await client.registrar.grades();
      expect(fake.lastCall['method'], 'registrarGrades');
      expect(res.data.stage, AcademicStage.graduate);
      expect(res.data.kind, GradeReportKind.firstDegree);
      expect(res.data.courses.single.courseName, 'Distributed Systems');
      expect(res.data.courses.single.grade, 'A');
      expect(res.metadata.source, ReadSource.live);
    });

    test('grades(source: ...) delegates to registrarGradesBySource', () async {
      final res =
          await client.registrar.grades(source: GradeSource.englishTranscript);
      expect(fake.lastCall['method'], 'registrarGradesBySource');
      expect(fake.lastCall['source'], native.GradeSourceDto.englishTranscript);
      expect(res.data.stage, AcademicStage.graduate);
      expect(res.data.kind, isNull);
      expect(res.data.courses.single.courseName, 'Advanced Algorithm Design');
      expect(res.data.courses.single.grade, 'A-');
    });

    test('exams maps ExamReport and ExamEntry DTOs', () async {
      final res = await client.registrar.exams();
      expect(res.data.stage, AcademicStage.undergraduate);
      expect(res.data.exams.single.courseCode, '30240184');
      expect(res.data.exams.single.courseName, 'Operating Systems');
      expect(res.data.exams.single.location, 'Six Teach 6A101');
    });
  });

  group('LearnClient', () {
    test('courses and announcements map DTOs including courseId, announcementId, and attachmentName', () async {
      final catalog = await client.learn.courses();
      expect(catalog.data.semester, '2026-2027-1');
      expect(catalog.data.courses.single.title, 'Machine Learning');

      expect(
        LearnClient.courseWebViewToken(catalog.data.courses.single.reference),
        'course-ref-1',
      );
      expect(LearnClient.courseWebViewToken(const _ExternalCourseRef()), isNull);
      expect(
        LearnClient.homeworkWebViewToken(const _ExternalHomeworkRef()),
        isNull,
      );

      final anns = await client.learn.announcements(catalog.data.courses.single.reference);
      expect(fake.lastCall['courseReferenceId'], 'course-ref-1');
      final item = anns.data.items.single;
      expect(item.courseId, '2026-2027-1-1001');
      expect(item.announcementId, 'ann-9001');
      expect(item.title, 'Midterm Syllabus');
      expect(item.attachmentName, 'syllabus.pdf');
      expect(item.publishedAt.isUtc, isTrue);
      expect(item.expiresAt?.isUtc, isTrue);
      expect(item.isImportant, isTrue);
    });

    test('announcementDetail forwards parameters and decodes blocks JSON', () async {
      final detail = await client.learn.announcementDetail(
        courseId: '2026-2027-1-1001',
        announcementId: 'ann-9001',
        fallbackBodyHtml: '<p>Fallback</p>',
        fallbackAttachmentName: 'syllabus.pdf',
      );
      expect(fake.lastCall['method'], 'learnAnnouncementDetailJson');
      expect(fake.lastCall['courseId'], '2026-2027-1-1001');
      expect(fake.lastCall['announcementId'], 'ann-9001');
      expect(fake.lastCall['fallbackBodyHtml'], '<p>Fallback</p>');
      expect(fake.lastCall['fallbackAttachmentName'], 'syllabus.pdf');
      expect((detail['blocks'] as List<dynamic>).length, 1);
      expect(detail['marked_read'], isTrue);
    });

    test('downloadAnnouncementAttachment forwards parameters and maps LearnAttachmentDownload', () async {
      final saved = await client.learn.downloadAnnouncementAttachment(
        courseId: '2026-2027-1-1001',
        announcementId: 'ann-9001',
        savePath: '/tmp/syllabus.pdf',
      );
      expect(fake.lastCall['method'], 'learnDownloadAnnouncementAttachment');
      expect(fake.lastCall['savePath'], '/tmp/syllabus.pdf');
      expect(saved.courseId, '2026-2027-1-1001');
      expect(saved.announcementId, 'ann-9001');
      expect(saved.fileName, 'syllabus.pdf');
      expect(saved.bytesWritten, BigInt.from(4096));
      expect(saved.status, 'ready');
    });
  });

  group('InvoiceClient', () {
    test('list, document, and downloadDocument forward parameters and map DTOs', () async {
      final page = await client.invoice.list(page: 1);
      expect(fake.lastCall['page'], 1);
      expect(page.data.total, BigInt.from(1));
      final rec = page.data.records.single;
      expect(rec.invoiceNo, 'INV-2026001');
      expect(rec.referenceId, 'inv-ref-1');

      final doc = await client.invoice.document(referenceId: rec.referenceId!);
      expect(fake.lastCall['referenceId'], 'inv-ref-1');
      expect(doc.data.bytes, Uint8List.fromList(<int>[0x25, 0x50, 0x44, 0x46]));

      final saved = await client.invoice.downloadDocument(
        referenceId: rec.referenceId!,
        savePath: '/tmp/invoice.pdf',
      );
      expect(fake.lastCall['method'], 'invoiceDownloadDocument');
      expect(fake.lastCall['savePath'], '/tmp/invoice.pdf');
      expect(saved.fileName, 'invoice.pdf');
      expect(saved.bytesWritten, BigInt.from(39426));
      expect(saved.status, 'ready');
    });
  });

  group('DiscoverLibClient', () {
    test('renewLoans and cancelHold forward IDs and decode JSON', () async {
      final renew = await client.discoverLib.renewLoans(<String>['loan-1', 'loan-2']);
      expect(fake.lastCall['method'], 'discoverLibRenewLoansJson');
      expect(fake.lastCall['loanIds'], <String>['loan-1', 'loan-2']);
      expect(renew['renewed'], <String>['loan-1', 'loan-2']);

      final cancel = await client.discoverLib.cancelHold('req-42');
      expect(fake.lastCall['method'], 'discoverLibCancelHoldJson');
      expect(fake.lastCall['requestId'], 'req-42');
      expect(cancel['cancelled'], isTrue);
    });
  });

  group('IdentityAuthClient second-factor methods', () {
    test('sendServiceSecondFactorCode maps method and AuthStatus', () async {
      final status = await client.auth.identity.sendServiceSecondFactorCode(
        SecondFactorMethod.sms,
      );
      expect(fake.lastCall['method'], 'sendServiceSecondFactorCode');
      expect(fake.lastCall['secondFactorMethod'], native.SecondFactorMethodDto.sms);
      expect(status.identity.state, AccountState.authenticated);
      expect(status.identity.username, '2024210001');
    });

    test('completeServiceSecondFactor forwards method and verificationCode', () async {
      final status = await client.auth.identity.completeServiceSecondFactor(
        method: SecondFactorMethod.totp,
        verificationCode: '123456',
      );
      expect(fake.lastCall['method'], 'completeServiceSecondFactor');
      expect(fake.lastCall['secondFactorMethod'], native.SecondFactorMethodDto.totp);
      expect(fake.lastCall['verificationCode'], '123456');
      expect(status.identity.state, AccountState.authenticated);
    });

    test('rejects SecondFactorMethod.unknown before calling native bridge', () async {
      expect(
        () => client.auth.identity.sendServiceSecondFactorCode(SecondFactorMethod.unknown),
        throwsArgumentError,
      );
    });
  });

  group('ThuKitClient runtime state methods', () {
    test('getCacheTtlConfig and setCacheTtlConfig round-trip values', () async {
      final initial = await client.getCacheTtlConfig();
      expect(fake.lastCall['method'], 'getCacheTtlConfig');
      expect(initial, const CacheTtlConfig());

      const updated = CacheTtlConfig(
        scheduleSecs: 3600,
        gradesSecs: 7200,
        examsSecs: 10800,
        coursesSecs: 86400,
        announcementsSecs: 1800,
        liveBalanceSecs: 600,
        transactionsSecs: 1200,
      );
      final applied = await client.setCacheTtlConfig(updated);
      expect(fake.lastCall['method'], 'setCacheTtlConfig');
      expect(applied, updated);
      expect(await client.getCacheTtlConfig(), updated);
    });

    test('setSemester forwards and returns normalized semester', () async {
      final sem = await client.setSemester('2025-2026-2');
      expect(fake.lastCall['method'], 'setSemester');
      expect(fake.lastCall['semester'], '2025-2026-2');
      expect(sem, '2025-2026-2');
    });

    test('setAcademicStage maps AcademicStage enum both ways', () async {
      final stage = await client.setAcademicStage(AcademicStage.graduate);
      expect(fake.lastCall['method'], 'setAcademicStage');
      expect(fake.lastCall['stage'], native.AcademicStageDto.graduate);
      expect(stage, AcademicStage.graduate);
    });
  });

  group('Core clients (Library, Cloud, Mail, Overview)', () {
    test('LibraryClient directory, floors, and reservations map DTOs', () async {
      final dir = await client.library.directory();
      expect(dir.data.libraries.single.name, 'Main Library North');
      expect(dir.data.libraries.single.availableSeats, BigInt.from(120));

      final floors = await client.library.floors(dir.data.libraries.single.reference!);
      expect(fake.lastCall['libraryReferenceId'], 'lib-ref-1');
      expect(floors.data.items.single.name, '2F');

      final res = await client.library.reservations();
      expect(res.data.reservations.single.position, '2F-A12');
    });

    test('CloudClient forwards auth mode/token and decodes JSON', () async {
      final info = await client.cloud.serverInfo();
      expect(info['version'], '11.0.5');
      expect(fake.lastCall['authMode'], 'session_cookie');

      final tokenCloud = client.cloud.withToken('tok-xyz');
      final repos = await tokenCloud.repos();
      expect(fake.lastCall['authMode'], 'token');
      expect(fake.lastCall['authToken'], 'tok-xyz');
      expect(repos.single['id'], 'repo-1');

      final entries = await tokenCloud.listDir(repoId: 'repo-1', path: '/docs');
      expect(fake.lastCall['path'], '/docs');
      expect(entries.single['name'], 'notes.md');

      final search = await tokenCloud.searchFiles(
        query: 'notes',
        repoId: 'repo-1',
        page: 1,
        perPage: 10,
      );
      expect(search['total'], 1);
    });

    test('MailClient forwards sid and parameters and decodes JSON', () async {
      final mail = client.mail.withSid('sid-abc');
      final folders = await mail.folders();
      expect(fake.lastCall['sid'], 'sid-abc');
      expect(folders.single['name'], 'INBOX');

      final msgs = await mail.messages(folderId: 1, start: 0, limit: 20);
      expect(fake.lastCall['sid'], 'sid-abc');
      expect(msgs['total'], 2);

      final msg = await mail.readMessage(messageId: 'm-1', markRead: true);
      expect(fake.lastCall['markRead'], isTrue);
      expect(msg['subject'], 'Welcome');

      final attrs = await mail.userAttrs(sid: 'sid-override');
      expect(fake.lastCall['sid'], 'sid-override');
      expect(attrs['email'], 'student@mails.tsinghua.edu.cn');
    });

    test('OverviewClient.day forwards ReadPolicy and maps DailyOverview DTO', () async {
      final res = await client.overview.day(
        '2026-12-17',
        policy: ReadPolicy.cacheOnly,
      );
      expect(fake.lastCall['date'], '2026-12-17');
      expect(fake.lastCall['policy'], native.ReadPolicyDto.cacheOnly);
      expect(res.data.semester, '2026-2027-1');
      expect(res.data.courseCount, 4);
      expect(res.data.todaySchedule.single.kind, OverviewScheduleKind.course);
      expect(res.data.todaySchedule.single.startsAtUtc.isUtc, isTrue);
      expect(res.data.upcomingTodos.single.title, 'Lab 4 Report');
      expect(res.metadata.source, ReadSource.memoryCache);
      expect(res.metadata.freshness, CacheFreshness.fresh);
    });
  });
}
