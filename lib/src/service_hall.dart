part of '../thukit.dart';

/// Cache behavior for an explicit service-hall read.
enum ServiceHallReadPolicy { cacheOnly, preferFreshCache, refresh }

/// One fixed read-only view from the online service hall.
enum ServiceHallTaskView { completed, drafts, copies, phases, unknown }

/// One read-only task shown in the online service hall.
class ServiceHallTask {
  const ServiceHallTask({
    required this.title,
    required this.status,
    required this.step,
    required this.applicationTime,
    this.progressPercent,
    this.procInstId,
    this.serviceId,
    this.workitemId,
    this.starRating,
    this.summary,
  });

  final String title;
  final String status;
  final String step;

  /// The source's displayed application/start time; it is not a deadline.
  final String applicationTime;

  final int? progressPercent;
  final String? procInstId;
  final String? serviceId;
  final String? workitemId;
  final int? starRating;
  final String? summary;
}

/// Pending service-hall tasks and the homepage's separately reported count.
class ServiceHallPending {
  ServiceHallPending({
    required List<ServiceHallTask> tasks,
    required this.reportedPendingCount,
    required this.coverage,
  }) : tasks = List.unmodifiable(tasks);

  final List<ServiceHallTask> tasks;

  /// The homepage count may exclude items merged from the returned task list.
  final int reportedPendingCount;

  final ReadCoverage coverage;
}

/// One display-only entry in the online service catalogue.
class ServiceHallService {
  const ServiceHallService({
    this.id,
    required this.name,
    required this.department,
    required this.kind,
    required this.inOpenPeriod,
  });

  final String? id;
  final String name;
  final String department;
  final String? kind;
  final bool? inOpenPeriod;
}

/// The service directory and the source's separately reported total.
class ServiceHallDirectory {
  ServiceHallDirectory({
    required List<ServiceHallService> services,
    required this.reportedTotal,
    required this.coverage,
  }) : services = List.unmodifiable(services);

  final List<ServiceHallService> services;
  final int reportedTotal;
  final ReadCoverage coverage;
}

/// Opaque, Client-bound selector for phase details.
///
/// Create one by reading [ServiceHallTask.phaseReference]. The identifier is
/// private to the Dart facade and does not expose the school's selector.
class ServiceHallPhaseReference {
  const ServiceHallPhaseReference._(this._id);

  final String _id;
}

/// One item in a completed, draft, copied, or phased workflow view.
class ServiceHallWorkflowTask {
  const ServiceHallWorkflowTask({
    required this.title,
    required this.status,
    required this.step,
    required this.applicationTime,
    required this.progressPercent,
    this.phaseReference,
    this.procInstId,
    this.serviceId,
    this.workitemId,
    this.starRating,
    this.summary,
  });

  final String title;
  final String status;
  final String step;

  /// The source's displayed application/start time; it is not a deadline.
  final String applicationTime;

  final int? progressPercent;
  final ServiceHallPhaseReference? phaseReference;
  final String? procInstId;
  final String? serviceId;
  final String? workitemId;
  final int? starRating;
  final String? summary;
}

/// One read-only service-hall task view and its reported total.
class ServiceHallTaskList {
  ServiceHallTaskList({
    required this.view,
    required List<ServiceHallWorkflowTask> tasks,
    required this.reportedTotal,
    required this.coverage,
  }) : tasks = List.unmodifiable(tasks);

  final ServiceHallTaskView view;
  final List<ServiceHallWorkflowTask> tasks;
  final int reportedTotal;
  final ReadCoverage coverage;
}

/// One service item shown within a workflow phase.
class ServiceHallPhaseItem {
  const ServiceHallPhaseItem({required this.name, required this.state});

  final String name;
  final String state;
}

/// One verified stage of a multi-step workflow.
class ServiceHallPhaseStep {
  ServiceHallPhaseStep({
    required this.order,
    required this.name,
    required this.state,
    required List<ServiceHallPhaseItem> items,
  }) : items = List.unmodifiable(items);

  final String order;
  final String name;
  final String state;
  final List<ServiceHallPhaseItem> items;
}

/// Verified, read-only stages for a selected workflow.
class ServiceHallPhaseDetails {
  ServiceHallPhaseDetails({required List<ServiceHallPhaseStep> steps})
      : steps = List.unmodifiable(steps);

  final List<ServiceHallPhaseStep> steps;
}

/// One approval step in a THOS task's processing history timeline.
class ServiceHallHistoryEntry {
  const ServiceHallHistoryEntry({
    required this.nodeName,
    required this.approver,
    required this.time,
    required this.opinion,
    required this.result,
    required this.state,
    required this.taskId,
    required this.hasAttachment,
  });

  final String nodeName;
  final String approver;
  final String time;
  final String opinion;
  final String result;
  final String state;
  final String taskId;
  final bool hasAttachment;

  factory ServiceHallHistoryEntry.fromJson(Map<String, dynamic> json) =>
      ServiceHallHistoryEntry(
        nodeName: (json['node_name'] as String?) ?? '',
        approver: (json['approver'] as String?) ?? '',
        time: (json['time'] as String?) ?? '',
        opinion: (json['opinion'] as String?) ?? '',
        result: (json['result'] as String?) ?? '',
        state: (json['state'] as String?) ?? '',
        taskId: (json['task_id'] as String?) ?? '',
        hasAttachment: (json['has_attachment'] as bool?) ?? false,
      );
}

/// Processing history timeline for one THOS task.
class ServiceHallTaskHistory {
  ServiceHallTaskHistory({
    required this.procInstId,
    required List<ServiceHallHistoryEntry> items,
  }) : items = List.unmodifiable(items);

  final String procInstId;
  final List<ServiceHallHistoryEntry> items;

  factory ServiceHallTaskHistory.fromJson(Map<String, dynamic> json) =>
      ServiceHallTaskHistory(
        procInstId: (json['proc_inst_id'] as String?) ?? '',
        items: ((json['items'] as List?) ?? const [])
            .whereType<Map>()
            .map((e) => ServiceHallHistoryEntry.fromJson(
                  Map<String, dynamic>.from(e),
                ))
            .toList(growable: false),
      );
}

/// One department/unit or category filter option in THOS.
class ServiceHallFilterOption {
  const ServiceHallFilterOption({required this.id, required this.name});

  final String id;
  final String name;

  factory ServiceHallFilterOption.fromJson(Map<String, dynamic> json) =>
      ServiceHallFilterOption(
        id: (json['id'] as String?) ?? '',
        name: (json['name'] as String?) ?? '',
      );
}

/// One scene filter option in THOS.
class ServiceHallFilterScene {
  const ServiceHallFilterScene({
    required this.id,
    required this.name,
    required this.categoryId,
    required this.categoryName,
  });

  final String id;
  final String name;
  final String categoryId;
  final String categoryName;

  factory ServiceHallFilterScene.fromJson(Map<String, dynamic> json) =>
      ServiceHallFilterScene(
        id: (json['id'] as String?) ?? '',
        name: (json['name'] as String?) ?? '',
        categoryId: (json['category_id'] as String?) ?? '',
        categoryName: (json['category_name'] as String?) ?? '',
      );
}

/// Directory filter metadata (units, categories, scenes, recent searches).
class ServiceHallFilterMetadata {
  ServiceHallFilterMetadata({
    required List<ServiceHallFilterOption> units,
    required List<ServiceHallFilterOption> categories,
    required List<ServiceHallFilterScene> scenes,
    required List<String> recentSearches,
  })  : units = List.unmodifiable(units),
        categories = List.unmodifiable(categories),
        scenes = List.unmodifiable(scenes),
        recentSearches = List.unmodifiable(recentSearches);

  final List<ServiceHallFilterOption> units;
  final List<ServiceHallFilterOption> categories;
  final List<ServiceHallFilterScene> scenes;
  final List<String> recentSearches;

  factory ServiceHallFilterMetadata.fromJson(Map<String, dynamic> json) =>
      ServiceHallFilterMetadata(
        units: ((json['units'] as List?) ?? const [])
            .whereType<Map>()
            .map((e) => ServiceHallFilterOption.fromJson(
                  Map<String, dynamic>.from(e),
                ))
            .toList(growable: false),
        categories: ((json['categories'] as List?) ?? const [])
            .whereType<Map>()
            .map((e) => ServiceHallFilterOption.fromJson(
                  Map<String, dynamic>.from(e),
                ))
            .toList(growable: false),
        scenes: ((json['scenes'] as List?) ?? const [])
            .whereType<Map>()
            .map((e) => ServiceHallFilterScene.fromJson(
                  Map<String, dynamic>.from(e),
                ))
            .toList(growable: false),
        recentSearches: ((json['recent_searches'] as List?) ?? const [])
            .whereType<String>()
            .toList(growable: false),
      );
}

/// Pre-application reminder info for one THOS service.
class ServiceHallServiceReminder {
  const ServiceHallServiceReminder({
    required this.serviceId,
    required this.title,
    required this.content,
    required this.enabled,
  });

  final String serviceId;
  final String title;
  final String content;
  final bool enabled;

  factory ServiceHallServiceReminder.fromJson(Map<String, dynamic> json) =>
      ServiceHallServiceReminder(
        serviceId: (json['service_id'] as String?) ?? '',
        title: (json['title'] as String?) ?? '',
        content: (json['content'] as String?) ?? '',
        enabled: (json['enabled'] as bool?) ?? false,
      );
}

/// Read-only online service-hall operations backed by this Client's Runtime.
class ServiceHallClient {
  ServiceHallClient._(this._handle);

  final native.ClientHandle _handle;

  /// Reads pending items using the caller-selected cache policy.
  ///
  /// This uses the same Rust Client, account state, transport, and request
  /// gate as the other SDK services. The result retains source, freshness,
  /// observation time, and completeness; failures remain typed exceptions.
  Future<ReadResult<ServiceHallPending>> pending({
    required ServiceHallReadPolicy policy,
  }) =>
      _sdkCall(() async => _pendingResult(await _handle.serviceHallPending(
            policy: _serviceHallPolicyDto(policy),
          )));

  /// Reads the complete service catalogue with source and completeness data.
  Future<ReadResult<ServiceHallDirectory>> services({
    required ServiceHallReadPolicy policy,
  }) =>
      _sdkCall(() async => _serviceHallDirectoryResult(
            await _handle.serviceHallServices(
              policy: _serviceHallPolicyDto(policy),
            ),
          ));

  /// Reads completed items, drafts, copies, or multi-stage workflows.
  ///
  /// Only a complete phase view supplies [ServiceHallPhaseReference] values.
  /// They become invalid when their Client's phase list is refreshed.
  Future<ReadResult<ServiceHallTaskList>> tasks({
    required ServiceHallTaskView view,
    required ServiceHallReadPolicy policy,
  }) =>
      _sdkCall(() async => _serviceHallTaskListResult(
            await _handle.serviceHallTasks(
              view: _serviceHallTaskViewDto(view),
              policy: _serviceHallPolicyDto(policy),
            ),
          ));

  /// Reads stage details from a task reference produced by this Client.
  Future<ReadResult<ServiceHallPhaseDetails>> phaseDetails({
    required ServiceHallPhaseReference reference,
    required ServiceHallReadPolicy policy,
  }) =>
      _sdkCall(() async => _serviceHallPhaseDetailsResult(
            await _handle.serviceHallPhaseDetails(
              referenceId: reference._id,
              policy: _serviceHallPolicyDto(policy),
            ),
          ));

  /// Searches and filters the THOS online service hall catalogue.
  Future<ReadResult<ServiceHallDirectory>> searchServices({
    String? keyword,
    String? categoryIds,
    String? unitId,
    String? firstCharacter,
    String? department,
    String? kind,
    bool openOnly = false,
    bool forceRefresh = false,
  }) =>
      _sdkCall(
        () async => _serviceHallDirectoryResult(
          await _handle.searchThosServices(
            keyword: keyword,
            categoryIds: categoryIds,
            unitId: unitId,
            firstCharacter: firstCharacter,
            department: department,
            kind: kind,
            openOnly: openOnly,
            forceRefresh: forceRefresh,
          ),
        ),
      );

  /// Reads the approval history timeline for one THOS task.
  Future<ServiceHallTaskHistory> taskHistory({required String procInstId}) =>
      _sdkCall(() async {
        final raw = await _handle.serviceHallTaskHistoryJson(
          procInstId: procInstId,
        );
        return ServiceHallTaskHistory.fromJson(
          Map<String, dynamic>.from(jsonDecode(raw) as Map),
        );
      });

  /// Reads the user's collected (favorited) THOS services.
  Future<List<ServiceHallService>> collectedServices() => _sdkCall(() async {
        final raw = await _handle.serviceHallCollectedServicesJson();
        final decoded = Map<String, dynamic>.from(jsonDecode(raw) as Map);
        final rows = (decoded['items'] as List?) ?? const [];
        return rows
            .whereType<Map>()
            .map((rawItem) {
              final m = Map<String, dynamic>.from(rawItem);
              return ServiceHallService(
                id: m['id'] as String?,
                name: (m['name'] as String?) ?? '',
                department: (m['department'] as String?) ?? '',
                kind: m['kind'] as String?,
                inOpenPeriod: m['in_open_period'] as bool?,
              );
            })
            .toList(growable: false);
      });

  /// Reads THOS service directory filter metadata (units, categories, scenes, recent searches).
  Future<ServiceHallFilterMetadata> filterMetadata() => _sdkCall(() async {
        final raw = await _handle.serviceHallFilterMetadataJson();
        return ServiceHallFilterMetadata.fromJson(
          Map<String, dynamic>.from(jsonDecode(raw) as Map),
        );
      });

  /// Reads the pre-application reminder for one THOS service.
  Future<ServiceHallServiceReminder> serviceReminder({
    required String serviceId,
  }) =>
      _sdkCall(() async {
        final raw = await _handle.serviceHallServiceReminderJson(
          serviceId: serviceId,
        );
        return ServiceHallServiceReminder.fromJson(
          Map<String, dynamic>.from(jsonDecode(raw) as Map),
        );
      });

  /// Collects or uncollects a THOS service.
  Future<void> setServiceCollected({
    required String serviceId,
    required bool collected,
  }) =>
      _sdkCall(
        () => _handle.serviceHallSetServiceCollected(
          serviceId: serviceId,
          collected: collected,
        ),
      );

  /// Aborts (withdraws) an active THOS application.
  Future<void> abortTask({required String procInstId}) =>
      _sdkCall(() => _handle.serviceHallAbortTask(procInstId: procInstId));

  /// Deletes a THOS draft.
  Future<void> deleteDraft({required String procInstId}) =>
      _sdkCall(() => _handle.serviceHallDeleteDraft(procInstId: procInstId));

  /// Marks one THOS unread copy as read.
  Future<void> markUnreadRead({
    required String procInstId,
    required String workitemId,
  }) =>
      _sdkCall(
        () => _handle.serviceHallMarkUnreadRead(
          procInstId: procInstId,
          workitemId: workitemId,
        ),
      );

  /// Marks all THOS unread copies as read.
  Future<void> markAllUnreadRead() =>
      _sdkCall(() => _handle.serviceHallMarkAllUnreadRead());

  /// Submits a service evaluation (score 1..5; content required when score <= 3).
  Future<void> submitServiceComment({
    required String serviceId,
    required String procInstId,
    required int score,
    String content = '',
  }) =>
      _sdkCall(
        () => _handle.serviceHallSubmitServiceComment(
          serviceId: serviceId,
          procInstId: procInstId,
          score: score,
          content: content,
        ),
      );

  /// Builds the validated canonical THOS WebView URL for one service ID.
  static Future<String> serviceWebViewUrl(String serviceId) async {
    await ThuKit.initialize();
    return _sdkCall(
      () => native.thosServiceWebviewUrl(serviceId: serviceId),
    );
  }
}

native.ServiceHallReadPolicyDto _serviceHallPolicyDto(
  ServiceHallReadPolicy value,
) =>
    switch (value) {
      ServiceHallReadPolicy.cacheOnly =>
        native.ServiceHallReadPolicyDto.cacheOnly,
      ServiceHallReadPolicy.preferFreshCache =>
        native.ServiceHallReadPolicyDto.preferFreshCache,
      ServiceHallReadPolicy.refresh => native.ServiceHallReadPolicyDto.refresh,
    };

native.ServiceHallTaskViewDto _serviceHallTaskViewDto(
  ServiceHallTaskView value,
) =>
    switch (value) {
      ServiceHallTaskView.completed => native.ServiceHallTaskViewDto.completed,
      ServiceHallTaskView.drafts => native.ServiceHallTaskViewDto.drafts,
      ServiceHallTaskView.copies => native.ServiceHallTaskViewDto.copies,
      ServiceHallTaskView.phases => native.ServiceHallTaskViewDto.phases,
      ServiceHallTaskView.unknown => native.ServiceHallTaskViewDto.unknown,
    };

ServiceHallTaskView _serviceHallTaskView(
  native.ServiceHallTaskViewDto value,
) =>
    switch (value) {
      native.ServiceHallTaskViewDto.completed => ServiceHallTaskView.completed,
      native.ServiceHallTaskViewDto.drafts => ServiceHallTaskView.drafts,
      native.ServiceHallTaskViewDto.copies => ServiceHallTaskView.copies,
      native.ServiceHallTaskViewDto.phases => ServiceHallTaskView.phases,
      native.ServiceHallTaskViewDto.unknown => ServiceHallTaskView.unknown,
    };

ReadResult<ServiceHallPending> _pendingResult(
  native.ServiceHallPendingResultDto value,
) =>
    ReadResult(
      data: ServiceHallPending(
        tasks: value.data.tasks
            .map(
              (task) => ServiceHallTask(
                title: task.title,
                status: task.status,
                step: task.step,
                applicationTime: task.applicationTime,
                progressPercent: task.progressPercent,
                procInstId: task.procInstId,
                serviceId: task.serviceId,
                workitemId: task.workitemId,
                starRating: task.starRating,
                summary: task.summary,
              ),
            )
            .toList(growable: false),
        reportedPendingCount: value.data.reportedPendingCount,
        coverage: _readCoverage(value.data.coverage),
      ),
      metadata: ReadMetadata(
        source: _readSource(value.metadata.source),
        freshness: _cacheFreshness(value.metadata.freshness),
        observedAt: DateTime.parse(value.metadata.observedAtUtc).toUtc(),
        coverage: _readCoverage(value.metadata.coverage),
        refreshFailureCode: value.metadata.refreshFailureCode,
      ),
    );

ReadResult<ServiceHallDirectory> _serviceHallDirectoryResult(
  native.ServiceHallDirectoryResultDto value,
) =>
    ReadResult(
      data: ServiceHallDirectory(
        services: value.data.services
            .map(
              (service) => ServiceHallService(
                id: service.id,
                name: service.name,
                department: service.department,
                kind: service.kind,
                inOpenPeriod: service.inOpenPeriod,
              ),
            )
            .toList(growable: false),
        reportedTotal: value.data.reportedTotal,
        coverage: _readCoverage(value.data.coverage),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<ServiceHallTaskList> _serviceHallTaskListResult(
  native.ServiceHallTaskListResultDto value,
) =>
    ReadResult(
      data: ServiceHallTaskList(
        view: _serviceHallTaskView(value.data.view),
        tasks: value.data.tasks
            .map(
              (task) => ServiceHallWorkflowTask(
                title: task.title,
                status: task.status,
                step: task.step,
                applicationTime: task.applicationTime,
                progressPercent: task.progressPercent,
                phaseReference: task.phaseReferenceId == null
                    ? null
                    : ServiceHallPhaseReference._(task.phaseReferenceId!),
                procInstId: task.procInstId,
                serviceId: task.serviceId,
                workitemId: task.workitemId,
                starRating: task.starRating,
                summary: task.summary,
              ),
            )
            .toList(growable: false),
        reportedTotal: value.data.reportedTotal,
        coverage: _readCoverage(value.data.coverage),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<ServiceHallPhaseDetails> _serviceHallPhaseDetailsResult(
  native.ServiceHallPhaseDetailsResultDto value,
) =>
    ReadResult(
      data: ServiceHallPhaseDetails(
        steps: value.data.steps
            .map(
              (step) => ServiceHallPhaseStep(
                order: step.order,
                name: step.name,
                state: step.state,
                items: step.items
                    .map(
                      (item) => ServiceHallPhaseItem(
                        name: item.name,
                        state: item.state,
                      ),
                    )
                    .toList(growable: false),
              ),
            )
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadMetadata _readMetadata(native.ReadMetadataDto value) => ReadMetadata(
      source: _readSource(value.source),
      freshness: _cacheFreshness(value.freshness),
      observedAt: DateTime.parse(value.observedAtUtc).toUtc(),
      coverage: _readCoverage(value.coverage),
      refreshFailureCode: value.refreshFailureCode,
    );

ReadSource _readSource(native.ReadSourceDto value) => switch (value) {
      native.ReadSourceDto.live => ReadSource.live,
      native.ReadSourceDto.memoryCache => ReadSource.memoryCache,
      native.ReadSourceDto.clientCache => ReadSource.clientCache,
      native.ReadSourceDto.persistentCache => ReadSource.persistentCache,
      native.ReadSourceDto.unknown => ReadSource.unknown,
    };

CacheFreshness _cacheFreshness(native.CacheFreshnessDto value) =>
    switch (value) {
      native.CacheFreshnessDto.fresh => CacheFreshness.fresh,
      native.CacheFreshnessDto.stale => CacheFreshness.stale,
      native.CacheFreshnessDto.notApplicable => CacheFreshness.notApplicable,
      native.CacheFreshnessDto.unknown => CacheFreshness.unknown,
    };

ReadCoverage _readCoverage(native.ReadCoverageDto value) => switch (value) {
      native.ReadCoverageDto.complete => ReadCoverage.complete,
      native.ReadCoverageDto.partialReadLimitReached =>
        ReadCoverage.partialReadLimitReached,
      native.ReadCoverageDto.partialSourceChanged =>
        ReadCoverage.partialSourceChanged,
      native.ReadCoverageDto.partialCompletionUnconfirmed =>
        ReadCoverage.partialCompletionUnconfirmed,
      native.ReadCoverageDto.unknown => ReadCoverage.unknown,
    };
