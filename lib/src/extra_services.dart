part of '../thukit.dart';

ReadResult<T> _decodeJsonReadResult<T>(
  String raw,
  T Function(Object? data) decode,
) {
  final envelope = jsonDecode(raw) as Map<String, dynamic>;
  final source = switch (envelope['source']) {
    'live' => ReadSource.live,
    'memory_cache' => ReadSource.memoryCache,
    'persistent_cache' => ReadSource.persistentCache,
    'client_cache' => ReadSource.clientCache,
    _ => ReadSource.clientCache,
  };
  final freshness = switch (envelope['freshness']) {
    'fresh' => CacheFreshness.fresh,
    'stale' => CacheFreshness.stale,
    'not_applicable' => CacheFreshness.notApplicable,
    _ => CacheFreshness.fresh,
  };
  final observedAt =
      DateTime.tryParse(envelope['observed_at']?.toString() ?? '')?.toUtc() ??
      DateTime.now().toUtc();
  return ReadResult<T>(
    data: decode(envelope['data']),
    metadata: ReadMetadata(
      source: source,
      freshness: freshness,
      observedAt: observedAt,
      coverage: ReadCoverage.complete,
    ),
  );
}

/// Channel selector for Tsinghua Hall (`/info/topx/list/json`).
enum HallChannel {
  performance('performance'),
  movie('movie'),
  artJungle('art_jungle'),
  lecture('lecture');

  const HallChannel(this.wireValue);
  final String wireValue;
}

/// Academic stage selector for course selection (`zhjwxk` / `yjsy`).
enum CourseSelectionStage {
  undergraduate('undergraduate'),
  graduate('graduate');

  const CourseSelectionStage(this.wireValue);
  final String wireValue;
}

/// Campus shuttle timetable and surrounding transit reader.
class CampusBusClient {
  CampusBusClient._(this._handle);

  final native.ClientHandle _handle;

  /// Fetches live campus shuttle timetable info as a JSON map.
  Future<Map<String, dynamic>> liveInfo() async {
    final raw = await _sdkCall(() => _handle.campusBusLiveInfoJson());
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Fetches live campus shuttle info or falls back to the built-in snapshot.
  Future<Map<String, dynamic>> liveOrFallback() async {
    final raw = await _sdkCall(() => _handle.campusBusLiveOrFallbackJson());
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Policy-aware cached variant of [liveOrFallback] backed by Rust ServiceCache.
  Future<ReadResult<Map<String, dynamic>>> liveOrFallbackWithPolicy({
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.campusBusLiveOrFallbackWithPolicyJson(
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, (d) => d as Map<String, dynamic>);
  }

  /// Returns the built-in offline campus shuttle timetable snapshot.
  Future<Map<String, dynamic>> builtinSnapshot() async {
    final raw = await _sdkCall(() => _handle.campusBusBuiltinSnapshotJson());
    return jsonDecode(raw) as Map<String, dynamic>;
  }
}

/// Tsinghua Hall (新清华学堂) public event reader.
class HallClient {
  HallClient._(this._handle);

  final native.ClientHandle _handle;

  /// Loads recent events for a channel (or custom numeric channel ID string).
  Future<List<Map<String, dynamic>>> recentEvents({
    HallChannel channel = HallChannel.performance,
    String? customChannelId,
    int top = 10,
  }) async {
    final raw = await _sdkCall(
      () => _handle.hallRecentEventsJson(
        channel: customChannelId ?? channel.wireValue,
        top: top,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads monthly calendar events (`YYYY-MM`).
  Future<List<Map<String, dynamic>>> calendar(String yearMonth) async {
    final raw = await _sdkCall(
      () => _handle.hallCalendarJson(yearMonth: yearMonth),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads paginated Tsinghua Hall schedule.
  Future<Map<String, dynamic>> schedule({int page = 1}) async {
    final raw = await _sdkCall(() => _handle.hallScheduleJson(page: page));
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Policy-aware cached variant of [schedule] backed by Rust ServiceCache.
  Future<ReadResult<Map<String, dynamic>>> scheduleWithPolicy({
    int page = 1,
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.hallScheduleWithPolicyJson(
        page: page,
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, (d) => d as Map<String, dynamic>);
  }

  /// Loads one Tsinghua Hall event detail by numeric ID.
  Future<Map<String, dynamic>> eventDetail(BigInt eventId) async {
    final raw = await _sdkCall(
      () => _handle.hallEventDetailJson(eventId: eventId),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }
}

/// Tsinghua Career Center (职业发展中心) reader.
class CareerClient {
  CareerClient._(this._handle);

  final native.ClientHandle _handle;

  /// Loads today's career fairs and talks.
  Future<List<Map<String, dynamic>>> todayFairs() async {
    final raw = await _sdkCall(() => _handle.careerTodayFairsJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads career events for a specific date (`YYYY-MM-DD`).
  Future<List<Map<String, dynamic>>> dayEvents(String date) async {
    final raw = await _sdkCall(() => _handle.careerDayEventsJson(date: date));
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Policy-aware cached variant of [dayEvents] backed by Rust ServiceCache.
  Future<ReadResult<List<Map<String, dynamic>>>> dayEventsWithPolicy(
    String date, {
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.careerDayEventsWithPolicyJson(
        date: date,
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, _decodeJsonMapList);
  }

  /// Searches career job posts.
  Future<List<Map<String, dynamic>>> jobPosts({
    String? keyword,
    String? employer,
    String? location,
    String? jobType,
    String? degree,
    int page = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.careerJobPostsJson(
        keyword: keyword,
        employer: employer,
        location: location,
        jobType: jobType,
        degree: degree,
        page: page,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads career job post category tabs.
  Future<List<Map<String, dynamic>>> jobPostTabs() async {
    final raw = await _sdkCall(() => _handle.careerJobPostTabsJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads a single career job post detail (`zpxxid`).
  Future<Map<String, dynamic>> jobPostDetail(String zpxxid) async {
    final raw = await _sdkCall(
      () => _handle.careerJobPostDetailJson(zpxxid: zpxxid),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }
}

/// Read-only campus extras client (off-campus e-resources, regulations,
/// teaching building study rooms, and graduate archive destination).
class CampusExtrasClient {
  CampusExtrasClient._(this._handle);

  final native.ClientHandle _handle;

  /// Loads the off-campus library e-resources navigation overview.
  Future<Map<String, dynamic>> offCampusEresources() async {
    final raw = await _sdkCall(
      () => _handle.campusExtrasOffCampusEresourcesJson(),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads the campus regulations search index overview.
  Future<Map<String, dynamic>> regulationsIndex() async {
    final raw = await _sdkCall(
      () => _handle.campusExtrasRegulationsIndexJson(),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads the teaching building study rooms overview.
  Future<Map<String, dynamic>> teachingBuildingRoomsOverview() async {
    final raw = await _sdkCall(
      () => _handle.campusExtrasTeachingBuildingRoomsOverviewJson(),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads the graduate archive destination query overview.
  Future<Map<String, dynamic>> archiveDestinationOverview() async {
    final raw = await _sdkCall(
      () => _handle.campusExtrasArchiveDestinationOverviewJson(),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }
}

/// Tsinghua Library real-time occupancy and headcount reader.
class LibraryTrafficClient {
  LibraryTrafficClient._(this._handle);

  final native.ClientHandle _handle;

  /// Loads the combined library occupancy snapshot.
  Future<Map<String, dynamic>> snapshot() async {
    final raw = await _sdkCall(() => _handle.libraryTrafficSnapshotJson());
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Policy-aware cached variant of [snapshot] backed by Rust ServiceCache.
  Future<ReadResult<Map<String, dynamic>>> snapshotWithPolicy({
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.libraryTrafficSnapshotWithPolicyJson(
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, (d) => d as Map<String, dynamic>);
  }

  /// Loads seat overview counts across library buildings.
  Future<List<Map<String, dynamic>>> seatOverview() async {
    final raw = await _sdkCall(() => _handle.libraryTrafficSeatOverviewJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads the current library inside headcount.
  Future<int> insideCount() =>
      _sdkCall(() => _handle.libraryTrafficInsideCount());
}

/// Discover Library (Primo) catalog and account reader.
class DiscoverLibClient {
  DiscoverLibClient._(this._handle);

  final native.ClientHandle _handle;

  /// Lists available Primo search scopes.
  Future<List<Map<String, dynamic>>> scopes() async {
    final raw = await _sdkCall(() => _handle.discoverLibScopesJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Searches the Discover Library catalog.
  Future<Map<String, dynamic>> search({
    required String keyword,
    String scope = 'default_scope',
    String sort = 'rank',
    String qInclude = '',
    int offset = 0,
    int pageSize = 20,
  }) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibSearchJson(
        keyword: keyword,
        scope: scope,
        sort: sort,
        qInclude: qInclude,
        offset: offset,
        pageSize: pageSize,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Fetches Alma real-time physical copy counts and shelf locations.
  Future<ReadResult<Map<String, dynamic>>> searchWithPolicy({
    required String keyword,
    String scope = 'default_scope',
    String sort = 'rank',
    String qInclude = '',
    int offset = 0,
    int pageSize = 20,
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibSearchWithPolicyJson(
        keyword: keyword,
        scope: scope,
        sort: sort,
        qInclude: qInclude,
        offset: offset,
        pageSize: pageSize,
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, (d) => d as Map<String, dynamic>);
  }

  Future<Map<String, dynamic>> almaHoldings(String mmsIdOrUrl) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibAlmaHoldingsJson(mmsIdOrUrl: mmsIdOrUrl),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  Future<ReadResult<Map<String, dynamic>>> almaHoldingsWithPolicy(
    String mmsIdOrUrl, {
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibAlmaHoldingsWithPolicyJson(
        mmsIdOrUrl: mmsIdOrUrl,
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, (d) => d as Map<String, dynamic>);
  }

  /// Loads account loan/request/fine counters.
  Future<Map<String, dynamic>> counters({String lang = 'zh'}) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibCountersJson(lang: lang),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Loads current library loans.
  Future<Map<String, dynamic>> loans({int offset = 0, int bulk = 20}) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibLoansJson(offset: offset, bulk: bulk),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  Future<ReadResult<Map<String, dynamic>>> loansWithPolicy({
    int offset = 0,
    int bulk = 20,
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibLoansWithPolicyJson(
        offset: offset,
        bulk: bulk,
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, (d) => d as Map<String, dynamic>);
  }

  /// Loads library loan history.
  Future<Map<String, dynamic>> loanHistory({
    int offset = 0,
    int bulk = 20,
  }) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibLoanHistoryJson(offset: offset, bulk: bulk),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Loads active hold requests.
  Future<List<Map<String, dynamic>>> requests() async {
    final raw = await _sdkCall(() => _handle.discoverLibRequestsJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads library fines.
  Future<List<Map<String, dynamic>>> fines() async {
    final raw = await _sdkCall(() => _handle.discoverLibFinesJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Renews the selected library loan IDs and returns the renewal result.
  Future<Map<String, dynamic>> renewLoans(List<String> loanIds) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibRenewLoansJson(loanIds: loanIds),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Cancels an active library hold / reservation request by `requestId`.
  Future<Map<String, dynamic>> cancelHold(String requestId) async {
    final raw = await _sdkCall(
      () => _handle.discoverLibCancelHoldJson(requestId: requestId),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }
}

/// Course selection and catalog reader (`zhjwxk` / `yjsy`).
class CourseSelectionClient {
  CourseSelectionClient._(this._handle);

  final native.ClientHandle _handle;

  /// Loads selected courses for one term.
  Future<List<Map<String, dynamic>>> selectedCourses({
    required String term,
    CourseSelectionStage stage = CourseSelectionStage.undergraduate,
  }) async {
    final raw = await _sdkCall(
      () => _handle.courseSelectionSelectedCoursesJson(
        stage: stage.wireValue,
        term: term,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads wish-list courses for one term.
  Future<List<Map<String, dynamic>>> wishList({
    required String term,
    CourseSelectionStage stage = CourseSelectionStage.undergraduate,
  }) async {
    final raw = await _sdkCall(
      () => _handle.courseSelectionWishListJson(
        stage: stage.wireValue,
        term: term,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Searches the Tsinghua course selection catalog.
  Future<List<Map<String, dynamic>>> searchCatalog({
    required String term,
    CourseSelectionStage stage = CourseSelectionStage.undergraduate,
    String? courseCode,
    String? courseSequence,
    String? courseName,
    String? department,
    String? instructor,
    int? page,
  }) async {
    final raw = await _sdkCall(
      () => _handle.courseSelectionSearchCatalogJson(
        stage: stage.wireValue,
        term: term,
        courseCode: courseCode,
        courseSequence: courseSequence,
        courseName: courseName,
        department: department,
        instructor: instructor,
        page: page,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }
}

/// Yuketang (雨课堂) read-only course, activity, presentation, and replay client.
class YuketangClient {
  YuketangClient._(this._handle);

  final native.ClientHandle _handle;

  /// Loads Yuketang user info.
  Future<Map<String, dynamic>> userInfo() async {
    final raw = await _sdkCall(() => _handle.yuketangUserInfoJson());
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Loads enrolled Yuketang courses.
  Future<List<Map<String, dynamic>>> courses() async {
    final raw = await _sdkCall(() => _handle.yuketangCoursesJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads Yuketang classroom activity logs.
  Future<Map<String, dynamic>> learnLogs({
    required BigInt classroomId,
    int page = 1,
    int offset = 0,
  }) async {
    final raw = await _sdkCall(
      () => _handle.yuketangLearnLogsJson(
        classroomId: classroomId,
        page: page,
        offset: offset,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Loads one Yuketang card detail.
  Future<Map<String, dynamic>> cardDetail({
    required BigInt classroomId,
    required BigInt cardId,
  }) async {
    final raw = await _sdkCall(
      () => _handle.yuketangCardDetailJson(
        classroomId: classroomId,
        cardId: cardId,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Loads one Yuketang presentation detail.
  Future<Map<String, dynamic>> presentation(BigInt presentationId) async {
    final raw = await _sdkCall(
      () => _handle.yuketangPresentationJson(presentationId: presentationId),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Loads Yuketang lesson replay metadata.
  Future<Map<String, dynamic>> replayInfo(BigInt lessonId) async {
    final raw = await _sdkCall(
      () => _handle.yuketangReplayInfoJson(lessonId: lessonId),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Starts a WeChat / Yuketang app QR code login session on `pro.yuketang.cn`.
  Future<YuketangQrLoginSession> startQrLogin() => _sdkCall(() async {
        final dto = await _handle.yuketangStartQrLogin();
        return YuketangQrLoginSession(
          qrContent: dto.qrContent,
          qrImage: dto.qrImage,
          token: dto.token,
          expiresAt: dto.expiresAt == null
              ? null
              : DateTime.tryParse(dto.expiresAt!),
        );
      });

  /// Long-polls QR login confirmation for [token] up to [timeoutSecs] seconds.
  Future<YuketangQrLoginPoll> pollQrLogin({
    required String token,
    int timeoutSecs = 10,
  }) =>
      _sdkCall(() async {
        final dto = await _handle.yuketangPollQrLogin(
          token: token,
          timeoutSecs: timeoutSecs,
        );
        return YuketangQrLoginPoll(
          status: dto.status,
          userId: dto.userId,
          hasSessionCookie: dto.hasSessionCookie,
          totpFlow: dto.totpFlow,
          totpToken: dto.totpToken,
          message: dto.message,
        );
      });

  /// Checks whether the client currently holds an active Yuketang session.
  Future<YuketangLoginStatus> checkLoginStatus() => _sdkCall(() async {
        final dto = await _handle.yuketangCheckLoginStatus();
        final user = dto.user;
        return YuketangLoginStatus(
          authenticated: dto.authenticated,
          hasSessionCookie: dto.hasSessionCookie,
          user: user == null
              ? null
              : YuketangUserInfo(
                  userId: user.userId,
                  name: user.name,
                  schoolNumber: user.schoolNumber,
                  schoolName: user.schoolName,
                  avatarUrl: user.avatarUrl,
                  email: user.email,
                ),
        );
      });
}

/// Authenticated Yuketang user summary.
class YuketangUserInfo {
  const YuketangUserInfo({
    required this.userId,
    required this.name,
    this.schoolNumber,
    this.schoolName,
    this.avatarUrl,
    this.email,
  });

  final BigInt userId;
  final String name;
  final String? schoolNumber;
  final String? schoolName;
  final String? avatarUrl;
  final String? email;
}

/// Started Yuketang WeChat / app QR code login session.
class YuketangQrLoginSession {
  const YuketangQrLoginSession({
    required this.qrContent,
    this.qrImage,
    required this.token,
    this.expiresAt,
  });

  /// URL payload to render as a QR code for WeChat / Yuketang app scanning.
  final String qrContent;

  /// Optional pre-rendered QR image URL/data URI if supplied by upstream.
  final String? qrImage;

  /// Signed JWT login token passed to [YuketangClient.pollQrLogin].
  final String token;

  /// Best-effort expiration timestamp decoded from the JWT `exp` claim.
  final DateTime? expiresAt;
}

/// Result of one [YuketangClient.pollQrLogin] call.
class YuketangQrLoginPoll {
  const YuketangQrLoginPoll({
    required this.status,
    this.userId,
    required this.hasSessionCookie,
    this.totpFlow,
    this.totpToken,
    this.message,
  });

  /// `"pending"`, `"authenticated"`, `"totp_required"`, or `"expired"`.
  final String status;
  final BigInt? userId;
  final bool hasSessionCookie;
  final String? totpFlow;
  final String? totpToken;
  final String? message;

  bool get isPending => status == 'pending';
  bool get isAuthenticated => status == 'authenticated';
  bool get isTotpRequired => status == 'totp_required';
  bool get isExpired => status == 'expired';
}

/// Current Yuketang authentication state.
class YuketangLoginStatus {
  const YuketangLoginStatus({
    required this.authenticated,
    required this.hasSessionCookie,
    this.user,
  });

  final bool authenticated;
  final bool hasSessionCookie;
  final YuketangUserInfo? user;
}

List<Map<String, dynamic>> _decodeJsonMapList(dynamic raw) {
  if (raw is! List<dynamic>) return const [];
  return raw.whereType<Map<String, dynamic>>().toList(growable: false);
}

Map<String, dynamic> _decodeJsonMap(dynamic raw) {
  if (raw is Map<String, dynamic>) return raw;
  if (raw is Map) {
    return raw.map((key, value) => MapEntry(key.toString(), value));
  }
  return const <String, dynamic>{};
}
