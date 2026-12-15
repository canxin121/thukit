part of '../thukit.dart';

// ---------------------------------------------------------------------------
// 1. Workbench DTOs
// ---------------------------------------------------------------------------

/// Academic calendar state returned by `/b/info/gxfw_fg/common/xl`.
class InfoAcademicCalendarState {
  const InfoAcademicCalendarState({
    required this.termCode,
    required this.termName,
    required this.termNameEn,
    required this.weekLabel,
    required this.weekdayLabel,
    required this.date,
    required this.dateLabel,
    required this.termStartDate,
  });

  factory InfoAcademicCalendarState.fromJson(Map<String, dynamic> json) =>
      InfoAcademicCalendarState(
        termCode: json['term_code'] as String? ?? '',
        termName: json['term_name'] as String? ?? '',
        termNameEn: json['term_name_en'] as String? ?? '',
        weekLabel: json['week_label'] as String? ?? '',
        weekdayLabel: json['weekday_label'] as String? ?? '',
        date: json['date'] as String? ?? '',
        dateLabel: json['date_label'] as String? ?? '',
        termStartDate: json['term_start_date'] as String? ?? '',
      );

  final String termCode;
  final String termName;
  final String termNameEn;
  final String weekLabel;
  final String weekdayLabel;
  final String date;
  final String dateLabel;
  final String termStartDate;
}

/// One pending todo entry inside a workbench todo group.
class InfoWorkbenchTodoItem {
  const InfoWorkbenchTodoItem({
    required this.title,
    required this.url,
    required this.createdAt,
  });

  factory InfoWorkbenchTodoItem.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchTodoItem(
        title: json['title'] as String? ?? '',
        url: json['url'] as String? ?? '',
        createdAt: json['created_at'] as String? ?? '',
      );

  final String title;
  final String url;
  final String createdAt;
}

/// A grouped application todo bucket from the INFO workbench.
class InfoWorkbenchTodoGroup {
  InfoWorkbenchTodoGroup({
    required this.id,
    required this.appId,
    required this.yyfwId,
    required this.appName,
    required this.department,
    required this.count,
    required this.updatedAt,
    required List<InfoWorkbenchTodoItem> items,
    this.todoType = '',
    this.moduleId = '',
    this.iconId = '',
  }) : items = List.unmodifiable(items);

  factory InfoWorkbenchTodoGroup.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchTodoGroup(
        id: json['id'] as String? ?? '',
        appId: json['app_id'] as String? ?? '',
        yyfwId: json['yyfw_id'] as String? ?? '',
        appName: json['app_name'] as String? ?? '',
        department: json['department'] as String? ?? '',
        count: (json['count'] as num?)?.toInt() ?? 0,
        updatedAt: json['updated_at'] as String? ?? '',
        items: _decodeList(json['items'], InfoWorkbenchTodoItem.fromJson),
        todoType: json['todo_type'] as String? ?? '',
        moduleId: json['module_id'] as String? ?? '',
        iconId: json['icon_id'] as String? ?? '',
      );

  final String id;
  final String appId;
  final String yyfwId;
  final String appName;
  final String department;
  final int count;
  final String updatedAt;
  final List<InfoWorkbenchTodoItem> items;
  final String todoType;
  final String moduleId;
  final String iconId;
}

/// A countdown/deadline entry on the INFO workbench.
class InfoWorkbenchDeadline {
  const InfoWorkbenchDeadline({
    required this.title,
    required this.url,
    required this.contentText,
    required this.daysRemaining,
    required this.datePrefix,
    required this.dateSuffix,
    this.id = '',
    this.titleEn = '',
    this.contentEn = '',
    this.urlEn = '',
    this.departmentCode = '',
    this.startRemindAtMs,
    this.startAtMs,
    this.inProgressDeadlineMs,
    this.deadlineMs,
  });

  factory InfoWorkbenchDeadline.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchDeadline(
        title: json['title'] as String? ?? '',
        url: json['url'] as String? ?? '',
        contentText: json['content_text'] as String? ?? '',
        daysRemaining: (json['days_remaining'] as num?)?.toInt() ?? 0,
        datePrefix: json['date_prefix'] as String? ?? '',
        dateSuffix: json['date_suffix'] as String? ?? '',
        id: json['id'] as String? ?? '',
        titleEn: json['title_en'] as String? ?? '',
        contentEn: json['content_en'] as String? ?? '',
        urlEn: json['url_en'] as String? ?? '',
        departmentCode: json['department_code'] as String? ?? '',
        startRemindAtMs: (json['start_remind_at_ms'] as num?)?.toInt(),
        startAtMs: (json['start_at_ms'] as num?)?.toInt(),
        inProgressDeadlineMs:
            (json['in_progress_deadline_ms'] as num?)?.toInt(),
        deadlineMs: (json['deadline_ms'] as num?)?.toInt(),
      );

  final String title;
  final String url;
  final String contentText;
  final int daysRemaining;
  final String datePrefix;
  final String dateSuffix;
  final String id;
  final String titleEn;
  final String contentEn;
  final String urlEn;
  final String departmentCode;
  final int? startRemindAtMs;
  final int? startAtMs;
  final int? inProgressDeadlineMs;
  final int? deadlineMs;
}

/// One portal message summary entry.
class InfoPortalMessage {
  const InfoPortalMessage({
    required this.id,
    required this.title,
    required this.source,
    required this.createdAt,
    required this.isRead,
  });

  factory InfoPortalMessage.fromJson(Map<String, dynamic> json) =>
      InfoPortalMessage(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        source: json['source'] as String? ?? '',
        createdAt: json['created_at'] as String? ?? '',
        isRead: json['is_read'] as bool? ?? false,
      );

  final String id;
  final String title;
  final String source;
  final String createdAt;
  final bool isRead;
}

/// Paginated portal message list response.
class InfoPortalMessagePage {
  InfoPortalMessagePage({
    required this.page,
    required this.totalPages,
    required this.totalRows,
    required List<InfoPortalMessage> items,
  }) : items = List.unmodifiable(items);

  factory InfoPortalMessagePage.fromJson(Map<String, dynamic> json) =>
      InfoPortalMessagePage(
        page: (json['page'] as num?)?.toInt() ?? 1,
        totalPages: (json['total_pages'] as num?)?.toInt() ?? 0,
        totalRows: (json['total_rows'] as num?)?.toInt() ?? 0,
        items: _decodeList(json['items'], InfoPortalMessage.fromJson),
      );

  final int page;
  final int totalPages;
  final int totalRows;
  final List<InfoPortalMessage> items;
}

/// Parsed portal message detail page.
class InfoPortalMessageDetail {
  const InfoPortalMessageDetail({
    required this.id,
    required this.title,
    required this.source,
    required this.createdAt,
    required this.contentText,
    required this.contentHtml,
  });

  factory InfoPortalMessageDetail.fromJson(Map<String, dynamic> json) =>
      InfoPortalMessageDetail(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        source: json['source'] as String? ?? '',
        createdAt: json['created_at'] as String? ?? '',
        contentText: json['content_text'] as String? ?? '',
        contentHtml: json['content_html'] as String? ?? '',
      );

  final String id;
  final String title;
  final String source;
  final String createdAt;
  final String contentText;
  final String contentHtml;
}

/// A frequent or favorite workbench application entry.
class InfoWorkbenchApp {
  const InfoWorkbenchApp({
    required this.favoriteId,
    required this.yyfwId,
    required this.name,
    required this.nameEn,
    required this.category,
    required this.department,
    required this.url,
    required this.mobileFriendly,
  });

  factory InfoWorkbenchApp.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchApp(
        favoriteId: json['favorite_id'] as String? ?? '',
        yyfwId: json['yyfw_id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        nameEn: json['name_en'] as String? ?? '',
        category: json['category'] as String? ?? '',
        department: json['department'] as String? ?? '',
        url: json['url'] as String? ?? '',
        mobileFriendly: json['mobile_friendly'] as bool? ?? false,
      );

  final String favoriteId;
  final String yyfwId;
  final String name;
  final String nameEn;
  final String category;
  final String department;
  final String url;
  final bool mobileFriendly;
}

/// Frequent and favorite workbench app lists returned together.
class InfoWorkbenchApps {
  InfoWorkbenchApps({
    required List<InfoWorkbenchApp> frequent,
    required List<InfoWorkbenchApp> favorite,
  })  : frequent = List.unmodifiable(frequent),
        favorite = List.unmodifiable(favorite);

  factory InfoWorkbenchApps.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchApps(
        frequent: _decodeList(json['frequent'], InfoWorkbenchApp.fromJson),
        favorite: _decodeList(json['favorite'], InfoWorkbenchApp.fromJson),
      );

  final List<InfoWorkbenchApp> frequent;
  final List<InfoWorkbenchApp> favorite;
}

/// One login audit log row.
class InfoLoginLogEntry {
  const InfoLoginLogEntry({
    required this.loginTime,
    required this.ipAddress,
    required this.locationOrNote,
  });

  factory InfoLoginLogEntry.fromJson(Map<String, dynamic> json) =>
      InfoLoginLogEntry(
        loginTime: json['login_time'] as String? ?? '',
        ipAddress: json['ip_address'] as String? ?? '',
        locationOrNote: json['location_or_note'] as String? ?? '',
      );

  final String loginTime;
  final String ipAddress;
  final String locationOrNote;
}

/// Aggregated INFO workbench snapshot.
class InfoWorkbenchSummary {
  InfoWorkbenchSummary({
    required this.calendar,
    required List<InfoWorkbenchTodoGroup> todoGroups,
    required this.totalTodoCount,
    required List<InfoWorkbenchDeadline> deadlines,
    required this.unreadMessageCount,
    required List<InfoPortalMessage> recentUnreadMessages,
    required this.lastLoginTime,
  })  : todoGroups = List.unmodifiable(todoGroups),
        deadlines = List.unmodifiable(deadlines),
        recentUnreadMessages = List.unmodifiable(recentUnreadMessages);

  factory InfoWorkbenchSummary.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchSummary(
        calendar: json['calendar'] is Map<String, dynamic>
            ? InfoAcademicCalendarState.fromJson(
                json['calendar'] as Map<String, dynamic>,
              )
            : null,
        todoGroups:
            _decodeList(json['todo_groups'], InfoWorkbenchTodoGroup.fromJson),
        totalTodoCount: (json['total_todo_count'] as num?)?.toInt() ?? 0,
        deadlines:
            _decodeList(json['deadlines'], InfoWorkbenchDeadline.fromJson),
        unreadMessageCount:
            (json['unread_message_count'] as num?)?.toInt() ?? 0,
        recentUnreadMessages: _decodeList(
          json['recent_unread_messages'],
          InfoPortalMessage.fromJson,
        ),
        lastLoginTime: json['last_login_time'] as String?,
      );

  final InfoAcademicCalendarState? calendar;
  final List<InfoWorkbenchTodoGroup> todoGroups;
  final int totalTodoCount;
  final List<InfoWorkbenchDeadline> deadlines;
  final int unreadMessageCount;
  final List<InfoPortalMessage> recentUnreadMessages;
  final String? lastLoginTime;
}

// ---------------------------------------------------------------------------
// 2. Campus Events DTOs
// ---------------------------------------------------------------------------

/// A single campus event item.
class InfoEventItem {
  InfoEventItem({
    required this.id,
    required this.title,
    this.titleEn,
    this.categoryCode,
    this.categoryName,
    required this.date,
    this.startTime,
    this.endTime,
    this.location,
    this.speaker,
    this.organizer,
    this.publisherCode,
    this.publisherName,
    this.departmentEn,
    this.summaryText,
    List<String> tags = const <String>[],
    this.isFavorited = false,
    this.isSubscribed = false,
    this.coverFileId,
    this.eventTypeEn,
    this.onlineUrl,
    this.handoutUrl,
  }) : tags = List.unmodifiable(tags);

  factory InfoEventItem.fromJson(Map<String, dynamic> json) => InfoEventItem(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        titleEn: json['title_en'] as String?,
        categoryCode: json['category_code'] as String?,
        categoryName: json['category_name'] as String?,
        eventTypeEn: json['event_type_en'] as String?,
        date: json['date'] as String? ?? '',
        startTime: json['start_time'] as String?,
        endTime: json['end_time'] as String?,
        location: json['location'] as String?,
        speaker: json['speaker'] as String?,
        organizer: json['organizer'] as String?,
        publisherCode: json['publisher_code'] as String?,
        publisherName: json['publisher_name'] as String?,
        departmentEn: json['department_en'] as String?,
        summaryText: json['summary_text'] as String?,
        tags: _decodeStringList(json['tags']),
        isFavorited: json['is_favorited'] as bool? ?? false,
        isSubscribed: json['is_subscribed'] as bool? ?? false,
        coverFileId: json['cover_file_id'] as String?,
        onlineUrl: json['online_url'] as String?,
        handoutUrl: json['handout_url'] as String?,
      );

  Map<String, dynamic> toJson() => <String, dynamic>{
        'id': id,
        'title': title,
        'title_en': titleEn,
        'category_code': categoryCode,
        'category_name': categoryName,
        'event_type_en': eventTypeEn,
        'date': date,
        'start_time': startTime,
        'end_time': endTime,
        'location': location,
        'speaker': speaker,
        'organizer': organizer,
        'publisher_code': publisherCode,
        'publisher_name': publisherName,
        'department_en': departmentEn,
        'summary_text': summaryText,
        'tags': tags,
        'is_favorited': isFavorited,
        'is_subscribed': isSubscribed,
        'cover_file_id': coverFileId,
        'online_url': onlineUrl,
        'handout_url': handoutUrl,
      };

  final String id;
  final String title;
  final String? titleEn;
  final String? categoryCode;
  final String? categoryName;
  final String? eventTypeEn;
  final String date;
  final String? startTime;
  final String? endTime;
  final String? location;
  final String? speaker;
  final String? organizer;
  final String? publisherCode;
  final String? publisherName;
  final String? departmentEn;
  final String? summaryText;
  final List<String> tags;
  final bool isFavorited;
  final bool isSubscribed;
  final String? coverFileId;
  final String? onlineUrl;
  final String? handoutUrl;
}

/// A group of campus events sharing a date label.
class InfoEventDateGroup {
  InfoEventDateGroup({
    required this.dateLabel,
    required List<InfoEventItem> events,
  }) : events = List.unmodifiable(events);

  factory InfoEventDateGroup.fromJson(Map<String, dynamic> json) =>
      InfoEventDateGroup(
        dateLabel: json['date_label'] as String? ?? '',
        events: _decodeList(json['events'], InfoEventItem.fromJson),
      );

  final String dateLabel;
  final List<InfoEventItem> events;
}

/// Paginated list of date-grouped campus events.
class InfoEventPage {
  InfoEventPage({
    required this.page,
    required this.totalPages,
    required this.totalRows,
    required this.hasMore,
    required List<InfoEventDateGroup> groups,
  }) : groups = List.unmodifiable(groups);

  factory InfoEventPage.fromJson(Map<String, dynamic> json) => InfoEventPage(
        page: (json['page'] as num?)?.toInt() ?? 1,
        totalPages: (json['total_pages'] as num?)?.toInt() ?? 0,
        totalRows: (json['total_rows'] as num?)?.toInt() ?? 0,
        hasMore: json['has_more'] as bool? ?? false,
        groups: _decodeList(json['groups'], InfoEventDateGroup.fromJson),
      );

  final int page;
  final int totalPages;
  final int totalRows;
  final bool hasMore;
  final List<InfoEventDateGroup> groups;
}

/// Hierarchical event category filter option.
class InfoEventCategoryOption {
  InfoEventCategoryOption({
    required this.code,
    required this.name,
    this.count,
    List<InfoEventCategoryOption> children = const <InfoEventCategoryOption>[],
  }) : children = List.unmodifiable(children);

  factory InfoEventCategoryOption.fromJson(Map<String, dynamic> json) =>
      InfoEventCategoryOption(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
        count: (json['count'] as num?)?.toInt(),
        children:
            _decodeList(json['children'], InfoEventCategoryOption.fromJson),
      );

  final String code;
  final String name;
  final int? count;
  final List<InfoEventCategoryOption> children;
}

/// Publishing department filter option for campus events.
class InfoEventDepartmentOption {
  const InfoEventDepartmentOption({
    required this.code,
    required this.name,
  });

  factory InfoEventDepartmentOption.fromJson(Map<String, dynamic> json) =>
      InfoEventDepartmentOption(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
      );

  final String code;
  final String name;
}

/// Combined event category and department filter options.
class InfoEventFilters {
  InfoEventFilters({
    required List<InfoEventCategoryOption> categories,
    required List<InfoEventDepartmentOption> departments,
  })  : categories = List.unmodifiable(categories),
        departments = List.unmodifiable(departments);

  factory InfoEventFilters.fromJson(Map<String, dynamic> json) =>
      InfoEventFilters(
        categories:
            _decodeList(json['categories'], InfoEventCategoryOption.fromJson),
        departments: _decodeList(
          json['departments'],
          InfoEventDepartmentOption.fromJson,
        ),
      );

  final List<InfoEventCategoryOption> categories;
  final List<InfoEventDepartmentOption> departments;
}

/// A related event link extracted from the detail page.
class InfoEventRelatedLink {
  const InfoEventRelatedLink({
    required this.id,
    required this.title,
    this.date,
  });

  factory InfoEventRelatedLink.fromJson(Map<String, dynamic> json) =>
      InfoEventRelatedLink(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        date: json['date'] as String?,
      );

  final String id;
  final String title;
  final String? date;
}

/// An attachment extracted from a campus event detail page.
class InfoEventAttachment {
  const InfoEventAttachment({
    required this.name,
    this.wjid,
    this.url,
  });

  factory InfoEventAttachment.fromJson(Map<String, dynamic> json) =>
      InfoEventAttachment(
        name: json['name'] as String? ?? '',
        wjid: json['wjid'] as String?,
        url: json['url'] as String?,
      );

  final String name;
  final String? wjid;
  final String? url;
}

/// Full parsed details of a campus event.
class InfoEventDetail {
  InfoEventDetail({
    required this.event,
    required this.bodyText,
    required this.bodyHtml,
    required List<String> externalLinks,
    required List<InfoEventRelatedLink> relatedEvents,
    List<InfoEventAttachment> attachments = const <InfoEventAttachment>[],
  })  : externalLinks = List.unmodifiable(externalLinks),
        relatedEvents = List.unmodifiable(relatedEvents),
        attachments = List.unmodifiable(attachments);

  factory InfoEventDetail.fromJson(Map<String, dynamic> json) =>
      InfoEventDetail(
        event: InfoEventItem.fromJson(
          json['event'] as Map<String, dynamic>? ?? const <String, dynamic>{},
        ),
        bodyText: json['body_text'] as String? ?? '',
        bodyHtml: json['body_html'] as String? ?? '',
        externalLinks: _decodeStringList(json['external_links']),
        relatedEvents: _decodeList(
          json['related_events'],
          InfoEventRelatedLink.fromJson,
        ),
        attachments: _decodeList(
          json['attachments'],
          InfoEventAttachment.fromJson,
        ),
      );

  final InfoEventItem event;
  final String bodyText;
  final String bodyHtml;
  final List<String> externalLinks;
  final List<InfoEventRelatedLink> relatedEvents;
  final List<InfoEventAttachment> attachments;
}

// ---------------------------------------------------------------------------
// 3. Portal Apps, Search & Department Guide DTOs
// ---------------------------------------------------------------------------

class PortalAppCategoryOption {
  const PortalAppCategoryOption({required this.code, required this.name});

  factory PortalAppCategoryOption.fromJson(Map<String, dynamic> json) =>
      PortalAppCategoryOption(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
      );

  final String code;
  final String name;
}

class PortalAppDepartmentOption {
  const PortalAppDepartmentOption({required this.code, required this.name});

  factory PortalAppDepartmentOption.fromJson(Map<String, dynamic> json) =>
      PortalAppDepartmentOption(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
      );

  final String code;
  final String name;
}

class PortalAppFilters {
  PortalAppFilters({
    required List<PortalAppCategoryOption> categories,
    required List<PortalAppDepartmentOption> departments,
  })  : categories = List.unmodifiable(categories),
        departments = List.unmodifiable(departments);

  factory PortalAppFilters.fromJson(Map<String, dynamic> json) =>
      PortalAppFilters(
        categories:
            _decodeList(json['categories'], PortalAppCategoryOption.fromJson),
        departments: _decodeList(
          json['departments'],
          PortalAppDepartmentOption.fromJson,
        ),
      );

  final List<PortalAppCategoryOption> categories;
  final List<PortalAppDepartmentOption> departments;
}

class PortalAppEntry {
  const PortalAppEntry({
    required this.yyfwId,
    required this.name,
    this.nameEn,
    this.categoryName,
    this.subcategoryName,
    this.departmentName,
    this.targetUrl,
    required this.mobileFriendly,
    required this.isFavorited,
    required this.roamingPath,
    this.deviceSupport,
    this.iconId,
    this.subcategoryCode,
    this.englishName,
  });

  factory PortalAppEntry.fromJson(Map<String, dynamic> json) => PortalAppEntry(
        yyfwId: json['yyfw_id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        nameEn: json['name_en'] as String? ?? json['english_name'] as String?,
        categoryName: json['category_name'] as String?,
        subcategoryName: json['subcategory_name'] as String?,
        departmentName: json['department_name'] as String?,
        targetUrl: json['target_url'] as String?,
        mobileFriendly: json['mobile_friendly'] as bool? ?? false,
        isFavorited: json['is_favorited'] as bool? ?? false,
        roamingPath: json['roaming_path'] as String? ?? '',
        deviceSupport: json['device_support'] as String?,
        iconId: json['icon_id'] as String?,
        subcategoryCode: json['subcategory_code'] as String?,
        englishName:
            json['english_name'] as String? ?? json['name_en'] as String?,
      );

  final String yyfwId;
  final String name;
  final String? nameEn;
  final String? categoryName;
  final String? subcategoryName;
  final String? departmentName;
  final String? targetUrl;
  final bool mobileFriendly;
  final bool isFavorited;
  final String roamingPath;
  final String? deviceSupport;
  final String? iconId;
  final String? subcategoryCode;
  final String? englishName;
}

class PortalAppCategoryGroup {
  PortalAppCategoryGroup({
    required this.categoryName,
    required List<PortalAppEntry> apps,
  }) : apps = List.unmodifiable(apps);

  factory PortalAppCategoryGroup.fromJson(Map<String, dynamic> json) =>
      PortalAppCategoryGroup(
        categoryName: json['category_name'] as String? ?? '',
        apps: _decodeList(json['apps'], PortalAppEntry.fromJson),
      );

  final String categoryName;
  final List<PortalAppEntry> apps;
}

class PortalSearchSuggestions {
  PortalSearchSuggestions({
    required List<String> recentQueries,
    required List<String> popularQueries,
    required List<PortalAppEntry> frequentApps,
  })  : recentQueries = List.unmodifiable(recentQueries),
        popularQueries = List.unmodifiable(popularQueries),
        frequentApps = List.unmodifiable(frequentApps);

  factory PortalSearchSuggestions.fromJson(Map<String, dynamic> json) =>
      PortalSearchSuggestions(
        recentQueries: _decodeStringList(json['recent_queries']),
        popularQueries: _decodeStringList(json['popular_queries']),
        frequentApps:
            _decodeList(json['frequent_apps'], PortalAppEntry.fromJson),
      );

  final List<String> recentQueries;
  final List<String> popularQueries;
  final List<PortalAppEntry> frequentApps;
}

class DepartmentGuideUnit {
  const DepartmentGuideUnit({required this.code, required this.name});

  factory DepartmentGuideUnit.fromJson(Map<String, dynamic> json) =>
      DepartmentGuideUnit(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
      );

  final String code;
  final String name;
}

class DepartmentPhoneEntry {
  const DepartmentPhoneEntry({
    this.departmentName,
    required this.officeName,
    required this.phone,
    this.location,
    this.duty,
  });

  factory DepartmentPhoneEntry.fromJson(Map<String, dynamic> json) =>
      DepartmentPhoneEntry(
        departmentName: json['department_name'] as String?,
        officeName: json['office_name'] as String? ?? '',
        phone: json['phone'] as String? ?? '',
        location: json['location'] as String?,
        duty: json['duty'] as String?,
      );

  final String? departmentName;
  final String officeName;
  final String phone;
  final String? location;
  final String? duty;
}

// ---------------------------------------------------------------------------
// 4. News Enhancements & Graduate / zhjw DTOs
// ---------------------------------------------------------------------------

class CampusHeadlineItem {
  const CampusHeadlineItem({
    required this.title,
    required this.url,
    required this.imageUrl,
    required this.summary,
  });

  factory CampusHeadlineItem.fromJson(Map<String, dynamic> json) =>
      CampusHeadlineItem(
        title: json['title'] as String? ?? '',
        url: json['url'] as String? ?? '',
        imageUrl: json['image_url'] as String? ?? '',
        summary: json['summary'] as String? ?? '',
      );

  final String title;
  final String url;
  final String imageUrl;
  final String summary;
}

class InfoStudentNewsChannel {
  const InfoStudentNewsChannel({
    required this.id,
    required this.name,
    required this.nameEn,
    required this.channelType,
  });

  factory InfoStudentNewsChannel.fromJson(Map<String, dynamic> json) =>
      InfoStudentNewsChannel(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        nameEn: json['name_en'] as String? ?? '',
        channelType: json['channel_type'] as String? ?? '',
      );

  final String id;
  final String name;
  final String nameEn;
  final String channelType;
}

class SelfPrintApplication {
  const SelfPrintApplication({
    required this.id,
    required this.kind,
    required this.titleOrType,
    required this.status,
    required this.createdAt,
    required this.copies,
    this.downloadPath,
  });

  factory SelfPrintApplication.fromJson(Map<String, dynamic> json) =>
      SelfPrintApplication(
        id: json['id'] as String? ?? '',
        kind: json['kind'] as String? ?? '',
        titleOrType: json['title_or_type'] as String? ?? '',
        status: json['status'] as String? ?? '',
        createdAt: json['created_at'] as String? ?? '',
        copies: (json['copies'] as num?)?.toInt() ?? 0,
        downloadPath: json['download_path'] as String?,
      );

  final String id;
  final String kind;
  final String titleOrType;
  final String status;
  final String createdAt;
  final int copies;
  final String? downloadPath;
}

class GraduateProgressSection {
  GraduateProgressSection({
    required this.title,
    required List<List<String>> rows,
  }) : rows = List.unmodifiable(
          rows.map((row) => List<String>.unmodifiable(row)),
        );

  factory GraduateProgressSection.fromJson(Map<String, dynamic> json) {
    final rawRows = json['rows'] as List<dynamic>? ?? const <dynamic>[];
    return GraduateProgressSection(
      title: json['title'] as String? ?? '',
      rows: rawRows
          .whereType<List<dynamic>>()
          .map((row) => row.map((cell) => cell.toString()).toList())
          .toList(),
    );
  }

  final String title;
  final List<List<String>> rows;
}

class GraduateProgressOverview {
  GraduateProgressOverview({
    required List<GraduateProgressSection> sections,
  }) : sections = List.unmodifiable(sections);

  factory GraduateProgressOverview.fromJson(Map<String, dynamic> json) =>
      GraduateProgressOverview(
        sections:
            _decodeList(json['sections'], GraduateProgressSection.fromJson),
      );

  final List<GraduateProgressSection> sections;
}

// ---------------------------------------------------------------------------
// Facade Client
// ---------------------------------------------------------------------------

/// INFO Portal workbench, campus events, portal apps, department guide,
/// news enhancements, and graduate `zhjw` read-only facade.

// ---------------------------------------------------------------------------
// 7. Additional INFO Portal DTOs (Workbench, Events, Apps, Search, Profile)
// ---------------------------------------------------------------------------

class InfoWorkbenchDoneTodo {
  const InfoWorkbenchDoneTodo({
    required this.title,
    required this.url,
    required this.createdAt,
  });

  factory InfoWorkbenchDoneTodo.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchDoneTodo(
        title: json['title'] as String? ?? '',
        url: json['url'] as String? ?? '',
        createdAt: json['created_at'] as String? ?? '',
      );

  final String title;
  final String url;
  final String createdAt;
}

class InfoWorkbenchDonePage {
  const InfoWorkbenchDonePage({
    required this.page,
    required this.totalPages,
    required this.totalRows,
    required this.items,
  });

  factory InfoWorkbenchDonePage.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchDonePage(
        page: (json['page'] as num?)?.toInt() ?? 1,
        totalPages: (json['total_pages'] as num?)?.toInt() ?? 0,
        totalRows: (json['total_rows'] as num?)?.toInt() ?? 0,
        items: _decodeList(json['items'], InfoWorkbenchDoneTodo.fromJson),
      );

  final int page;
  final int totalPages;
  final int totalRows;
  final List<InfoWorkbenchDoneTodo> items;
}

class InfoFavoriteDepartment {
  const InfoFavoriteDepartment({
    required this.code,
    required this.name,
  });

  factory InfoFavoriteDepartment.fromJson(Map<String, dynamic> json) =>
      InfoFavoriteDepartment(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
      );

  final String code;
  final String name;
}

class InfoEventMonthDay {
  InfoEventMonthDay({
    required this.date,
    required this.count,
    required this.hasEvents,
    List<InfoEventItem> events = const <InfoEventItem>[],
  }) : events = List.unmodifiable(events);

  factory InfoEventMonthDay.fromJson(Map<String, dynamic> json) =>
      InfoEventMonthDay(
        date: json['date'] as String? ?? '',
        count: (json['count'] as num?)?.toInt() ?? 0,
        hasEvents: json['has_events'] as bool? ?? false,
        events: _decodeList(json['events'], InfoEventItem.fromJson),
      );

  final String date;
  final int count;
  final bool hasEvents;
  final List<InfoEventItem> events;
}

class InfoEventSubscriptionRule {
  const InfoEventSubscriptionRule({
    required this.id,
    required this.categories,
    required this.departments,
    this.keyword,
  });

  factory InfoEventSubscriptionRule.fromJson(Map<String, dynamic> json) =>
      InfoEventSubscriptionRule(
        id: json['id'] as String? ?? '',
        categories: _decodeStringList(json['categories']),
        departments: _decodeStringList(json['departments']),
        keyword: json['keyword'] as String?,
      );

  final String id;
  final List<String> categories;
  final List<String> departments;
  final String? keyword;
}

class InfoEventWriteResult {
  const InfoEventWriteResult({
    required this.accepted,
    this.message,
    this.objectId,
  });

  factory InfoEventWriteResult.fromJson(Map<String, dynamic> json) =>
      InfoEventWriteResult(
        accepted: json['accepted'] as bool? ?? false,
        message: json['message'] as String?,
        objectId: json['object_id'] as String?,
      );

  final bool accepted;
  final String? message;
  final String? objectId;
}

class PortalUnifiedSearchCounts {
  const PortalUnifiedSearchCounts({
    required this.allTotal,
    required this.newsTotal,
    required this.eventsTotal,
    required this.appsTotal,
    required this.personalTotal,
  });

  factory PortalUnifiedSearchCounts.fromJson(Map<String, dynamic> json) =>
      PortalUnifiedSearchCounts(
        allTotal: (json['all_total'] as num?)?.toInt() ?? 0,
        newsTotal: (json['news_total'] as num?)?.toInt() ?? 0,
        eventsTotal: (json['events_total'] as num?)?.toInt() ?? 0,
        appsTotal: (json['apps_total'] as num?)?.toInt() ?? 0,
        personalTotal: (json['personal_total'] as num?)?.toInt() ?? 0,
      );

  final int allTotal;
  final int newsTotal;
  final int eventsTotal;
  final int appsTotal;
  final int personalTotal;
}

class PortalUnifiedSearchItem {
  const PortalUnifiedSearchItem({
    required this.id,
    required this.kind,
    required this.title,
    this.department,
    this.publishedAt,
    this.summary,
    this.url,
    this.category,
    this.location,
  });

  factory PortalUnifiedSearchItem.fromJson(Map<String, dynamic> json) =>
      PortalUnifiedSearchItem(
        id: json['id'] as String? ?? '',
        kind: json['kind'] as String? ?? 'unknown',
        title: json['title'] as String? ?? '',
        department: json['department'] as String?,
        publishedAt: json['published_at'] as String?,
        summary: json['summary'] as String?,
        url: json['url'] as String?,
        category: json['category'] as String?,
        location: json['location'] as String?,
      );

  final String id;
  final String kind;
  final String title;
  final String? department;
  final String? publishedAt;
  final String? summary;
  final String? url;
  final String? category;
  final String? location;
}

class PortalUnifiedSearchPage {
  const PortalUnifiedSearchPage({
    required this.page,
    required this.pageSize,
    required this.totalRows,
    required this.totalPages,
    required this.hasMore,
    required this.items,
  });

  factory PortalUnifiedSearchPage.fromJson(Map<String, dynamic> json) =>
      PortalUnifiedSearchPage(
        page: (json['page'] as num?)?.toInt() ?? 1,
        pageSize: (json['page_size'] as num?)?.toInt() ?? 10,
        totalRows: (json['total_rows'] as num?)?.toInt() ?? 0,
        totalPages: (json['total_pages'] as num?)?.toInt() ?? 0,
        hasMore: json['has_more'] as bool? ?? false,
        items: _decodeList(json['items'], PortalUnifiedSearchItem.fromJson),
      );

  final int page;
  final int pageSize;
  final int totalRows;
  final int totalPages;
  final bool hasMore;
  final List<PortalUnifiedSearchItem> items;
}

class DepartmentServiceItem {
  const DepartmentServiceItem({
    this.id,
    required this.title,
    this.departmentName,
    this.location,
    this.phone,
    this.onlineUrl,
    this.description,
  });

  factory DepartmentServiceItem.fromJson(Map<String, dynamic> json) =>
      DepartmentServiceItem(
        id: json['id'] as String?,
        title: json['title'] as String? ?? '',
        departmentName: json['department_name'] as String?,
        location: json['location'] as String?,
        phone: json['phone'] as String?,
        onlineUrl: json['online_url'] as String?,
        description: json['description'] as String?,
      );

  final String? id;
  final String title;
  final String? departmentName;
  final String? location;
  final String? phone;
  final String? onlineUrl;
  final String? description;
}

class InfoHomeNewsItem {
  const InfoHomeNewsItem({
    required this.id,
    required this.title,
    required this.publishedAt,
    required this.department,
    required this.url,
    required this.isPinned,
  });

  factory InfoHomeNewsItem.fromJson(Map<String, dynamic> json) =>
      InfoHomeNewsItem(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        publishedAt: json['published_at'] as String? ?? '',
        department: json['department'] as String? ?? '',
        url: json['url'] as String? ?? '',
        isPinned: json['is_pinned'] as bool? ?? false,
      );

  final String id;
  final String title;
  final String publishedAt;
  final String department;
  final String url;
  final bool isPinned;
}

class InfoDownloadedFile {
  const InfoDownloadedFile({
    this.filename,
    this.contentType,
    required this.bytes,
  });

  final String? filename;
  final String? contentType;
  final Uint8List bytes;
}

class GraduateEnglishCourseGrade {
  const GraduateEnglishCourseGrade({
    required this.courseName,
    required this.credit,
    required this.grade,
    this.gradePoint,
    required this.semester,
  });

  factory GraduateEnglishCourseGrade.fromJson(Map<String, dynamic> json) =>
      GraduateEnglishCourseGrade(
        courseName: json['course_name'] as String? ?? '',
        credit: (json['credit'] as num?)?.toDouble() ?? 0.0,
        grade: json['grade'] as String? ?? '',
        gradePoint: (json['grade_point'] as num?)?.toDouble(),
        semester: json['semester'] as String? ?? '',
      );

  final String courseName;
  final double credit;
  final String grade;
  final double? gradePoint;
  final String semester;
}

class GraduateEnglishTranscript {
  const GraduateEnglishTranscript({
    required this.stage,
    this.undergraduateReport,
    required this.courses,
  });

  factory GraduateEnglishTranscript.fromJson(Map<String, dynamic> json) =>
      GraduateEnglishTranscript(
        stage: json['stage']?.toString() ?? '',
        undergraduateReport: json['undergraduate_report']?.toString(),
        courses:
            _decodeList(json['courses'], GraduateEnglishCourseGrade.fromJson),
      );

  final String stage;
  final String? undergraduateReport;
  final List<GraduateEnglishCourseGrade> courses;
}

class InfoUserProfile {
  const InfoUserProfile({
    required this.userId,
    this.name,
    this.unitCode,
    this.unitName,
    this.identityType,
    this.email,
    this.phone,
    this.username,
    this.avatarBase64,
    this.avatarContentType,
    this.academicStage,
    this.maskedPhone,
    this.enName,
    this.major,
    this.enrollmentYm,
    this.campus,
    required this.rawFields,
  });

  factory InfoUserProfile.fromJson(Map<String, dynamic> json) {
    final raw = json['raw_fields'];
    final map = <String, String>{};
    if (raw is Map<String, dynamic>) {
      for (final entry in raw.entries) {
        map[entry.key] = entry.value?.toString() ?? '';
      }
    }
    return InfoUserProfile(
      userId: json['user_id'] as String? ?? '',
      name: json['name'] as String?,
      unitCode: json['unit_code'] as String?,
      unitName: json['unit_name'] as String?,
      identityType: json['identity_type'] as String?,
      email: json['email'] as String?,
      phone: json['phone'] as String?,
      username: json['username'] as String?,
      avatarBase64: json['avatar_base64'] as String?,
      avatarContentType: json['avatar_content_type'] as String?,
      academicStage: json['academic_stage'] as String?,
      maskedPhone: json['masked_phone'] as String?,
      enName: json['en_name'] as String?,
      major: json['major'] as String?,
      enrollmentYm: json['enrollment_ym'] as String?,
      campus: json['campus'] as String?,
      rawFields: Map.unmodifiable(map),
    );
  }

  final String userId;
  final String? name;
  final String? unitCode;
  final String? unitName;
  final String? identityType;
  final String? email;
  final String? phone;
  final String? username;
  final String? avatarBase64;
  final String? avatarContentType;
  final String? academicStage;
  final String? maskedPhone;
  final String? enName;
  final String? major;
  final String? enrollmentYm;
  final String? campus;
  final Map<String, String> rawFields;

  /// Decoded avatar image bytes when [avatarBase64] is valid base64.
  Uint8List? get avatarBytes {
    final raw = avatarBase64?.trim();
    if (raw == null || raw.isEmpty) return null;
    try {
      final decoded = base64Decode(raw);
      return decoded.isEmpty ? null : decoded;
    } catch (_) {
      return null;
    }
  }

  /// Localized academic stage or identity label for display.
  String? get displayAcademicStage {
    final role = identityType?.trim();
    if (role != null && role.isNotEmpty) return role;
    return switch (academicStage?.trim().toLowerCase()) {
      'undergraduate' => '本科生',
      'graduate' => '研究生',
      'faculty' => '教职工',
      _ => null,
    };
  }

  /// Masked phone number preferred for UI display.
  String? get displayPhone {
    final masked = maskedPhone?.trim();
    if (masked != null && masked.isNotEmpty) return masked;
    final fallback = phone?.trim();
    return (fallback != null && fallback.isNotEmpty) ? fallback : null;
  }
}

/// Aggregate counts from 师生综合服务大厅 (`queryServiceCount`).
class InfoServiceHallCount {
  const InfoServiceHallCount({
    required this.onlineCount,
    required this.totalItems,
    required this.totalViews,
  });

  factory InfoServiceHallCount.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallCount(
        onlineCount: (json['online_count'] as num?)?.toInt() ?? 0,
        totalItems: (json['total_items'] as num?)?.toInt() ?? 0,
        totalViews: (json['total_views'] as num?)?.toInt() ?? 0,
      );

  final int onlineCount;
  final int totalItems;
  final int totalViews;
}

/// One service item in 师生综合服务大厅 (`queryServiceList`,
/// `queryCommonServiceList`, `queryFavoritesServiceList`).
class InfoServiceHallItem {
  const InfoServiceHallItem({
    required this.sxid,
    this.id,
    this.code,
    required this.name,
    this.englishName,
    this.department,
    this.handlingMode,
    required this.userRoles,
    this.rawUserRoleCodes,
    required this.views,
    this.appId,
    this.windowLocation,
    this.status,
    required this.detailUrl,
  });

  factory InfoServiceHallItem.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallItem(
        sxid: json['sxid'] as String? ?? '',
        id: json['id'] as String?,
        code: json['code'] as String?,
        name: json['name'] as String? ?? '',
        englishName: json['english_name'] as String?,
        department: json['department'] as String?,
        handlingMode: json['handling_mode'] as String?,
        userRoles: _decodeStringList(json['user_roles']),
        rawUserRoleCodes: json['raw_user_role_codes'] as String?,
        views: (json['views'] as num?)?.toInt() ?? 0,
        appId: json['app_id'] as String?,
        windowLocation: json['window_location'] as String?,
        status: json['status'] as String?,
        detailUrl: json['detail_url'] as String? ?? '',
      );

  final String sxid;
  final String? id;
  final String? code;
  final String name;
  final String? englishName;
  final String? department;
  final String? handlingMode;
  final List<String> userRoles;
  final String? rawUserRoleCodes;
  final int views;
  final String? appId;
  final String? windowLocation;
  final String? status;
  final String detailUrl;
}

/// Paginated 师生综合服务大厅 list response (`queryServiceList`).
class InfoServiceHallPage {
  const InfoServiceHallPage({
    required this.currentPage,
    required this.perPage,
    required this.totalRows,
    required this.totalPages,
    required this.items,
  });

  factory InfoServiceHallPage.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallPage(
        currentPage: (json['current_page'] as num?)?.toInt() ?? 1,
        perPage: (json['per_page'] as num?)?.toInt() ?? 10,
        totalRows: (json['total_rows'] as num?)?.toInt() ?? 0,
        totalPages: (json['total_pages'] as num?)?.toInt() ?? 0,
        items: _decodeList(json['items'], InfoServiceHallItem.fromJson),
      );

  final int currentPage;
  final int perPage;
  final int totalRows;
  final int totalPages;
  final List<InfoServiceHallItem> items;
}

/// One filter dictionary option from `queryServiceInitCode`.
class InfoServiceHallCodeOption {
  const InfoServiceHallCodeOption({required this.code, required this.name});

  factory InfoServiceHallCodeOption.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallCodeOption(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
      );

  final String code;
  final String name;
}

/// Filter code dictionaries from `queryServiceInitCode`.
class InfoServiceHallInitCodes {
  const InfoServiceHallInitCodes({
    required this.roles,
    required this.businessTypes,
    required this.handlingModes,
    required this.departments,
  });

  factory InfoServiceHallInitCodes.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallInitCodes(
        roles: _decodeList(json['roles'], InfoServiceHallCodeOption.fromJson),
        businessTypes: _decodeList(
          json['business_types'],
          InfoServiceHallCodeOption.fromJson,
        ),
        handlingModes: _decodeList(
          json['handling_modes'],
          InfoServiceHallCodeOption.fromJson,
        ),
        departments: _decodeList(
          json['departments'],
          InfoServiceHallCodeOption.fromJson,
        ),
      );

  final List<InfoServiceHallCodeOption> roles;
  final List<InfoServiceHallCodeOption> businessTypes;
  final List<InfoServiceHallCodeOption> handlingModes;
  final List<InfoServiceHallCodeOption> departments;
}

/// Portal application description from `getYyfwjs?yyfwid=...`.
class InfoPortalAppDescription {
  const InfoPortalAppDescription({
    required this.appId,
    this.name,
    required this.description,
    this.department,
    this.contact,
  });

  factory InfoPortalAppDescription.fromJson(Map<String, dynamic> json) =>
      InfoPortalAppDescription(
        appId: json['app_id'] as String? ?? '',
        name: json['name'] as String?,
        description: json['description'] as String? ?? '',
        department: json['department'] as String?,
        contact: json['contact'] as String?,
      );

  final String appId;
  final String? name;
  final String description;
  final String? department;
  final String? contact;
}

/// One detailed record in the user's portal search history (`getSearchData`).
class InfoPortalSearchHistoryEntry {
  const InfoPortalSearchHistoryEntry({
    required this.keyword,
    this.id,
    this.searchTime,
    this.searchType,
  });

  factory InfoPortalSearchHistoryEntry.fromJson(Map<String, dynamic> json) =>
      InfoPortalSearchHistoryEntry(
        keyword: json['keyword'] as String? ?? '',
        id: json['id'] as String?,
        searchTime: json['search_time'] as String?,
        searchType: json['search_type'] as String?,
      );

  final String keyword;
  final String? id;
  final String? searchTime;
  final String? searchType;
}

/// User's recent portal search history from `getSearchData`.
class InfoPortalSearchHistory {
  const InfoPortalSearchHistory({
    required this.recentQueries,
    required this.popularQueries,
    required this.entries,
  });

  factory InfoPortalSearchHistory.fromJson(Map<String, dynamic> json) =>
      InfoPortalSearchHistory(
        recentQueries: _decodeStringList(json['recent_queries']),
        popularQueries: _decodeStringList(json['popular_queries']),
        entries: _decodeList(
          json['entries'],
          InfoPortalSearchHistoryEntry.fromJson,
        ),
      );

  final List<String> recentQueries;
  final List<String> popularQueries;
  final List<InfoPortalSearchHistoryEntry> entries;
}

/// Node in the portal app category / responsible department filter tree.
class InfoPortalFilterTreeNode {
  const InfoPortalFilterTreeNode({
    required this.code,
    required this.name,
    this.parentCode,
    required this.children,
  });

  factory InfoPortalFilterTreeNode.fromJson(Map<String, dynamic> json) =>
      InfoPortalFilterTreeNode(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
        parentCode: json['parent_code'] as String?,
        children: _decodeList(
          json['children'],
          InfoPortalFilterTreeNode.fromJson,
        ),
      );

  final String code;
  final String name;
  final String? parentCode;
  final List<InfoPortalFilterTreeNode> children;
}

/// Portal app category & responsible department filter tree (`getYwlbAndFzbm?sbsp=p`).
class InfoPortalFilterTree {
  const InfoPortalFilterTree({
    required this.categories,
    required this.departments,
  });

  factory InfoPortalFilterTree.fromJson(Map<String, dynamic> json) =>
      InfoPortalFilterTree(
        categories: _decodeList(
          json['categories'],
          InfoPortalFilterTreeNode.fromJson,
        ),
        departments: _decodeList(
          json['departments'],
          InfoPortalFilterTreeNode.fromJson,
        ),
      );

  final List<InfoPortalFilterTreeNode> categories;
  final List<InfoPortalFilterTreeNode> departments;
}

class InfoPortalClient {
  InfoPortalClient._(this._handle);

  final native.ClientHandle _handle;

  /// Loads the aggregated INFO workbench snapshot.
  Future<InfoWorkbenchSummary> workbenchSummary() async {
    final raw = await _sdkCall(() => _handle.infoWorkbenchSummaryJson());
    return InfoWorkbenchSummary.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads one page of INFO portal messages (`readOnly: false` for unread,
  /// `true` for read).
  Future<InfoPortalMessagePage> portalMessages({
    bool readOnly = false,
    int page = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoPortalMessagesJson(readOnlyFlag: readOnly, page: page),
    );
    return InfoPortalMessagePage.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads one INFO portal message detail page.
  Future<InfoPortalMessageDetail> portalMessageDetail(String msgId) async {
    final raw = await _sdkCall(
      () => _handle.infoPortalMessageDetailJson(msgId: msgId),
    );
    return InfoPortalMessageDetail.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Marks one INFO portal message as read.
  Future<void> markPortalMessageRead(String msgId) =>
      _sdkCall(() => _handle.markInfoPortalMessageRead(msgId: msgId));

  /// Loads frequent and favorite workbench apps.
  Future<InfoWorkbenchApps> workbenchApps() async {
    final raw = await _sdkCall(() => _handle.infoWorkbenchAppsJson());
    return InfoWorkbenchApps.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Loads INFO portal login logs.
  Future<List<InfoLoginLogEntry>> loginLogs() async {
    final raw = await _sdkCall(() => _handle.infoLoginLogsJson());
    return _decodeList(jsonDecode(raw), InfoLoginLogEntry.fromJson);
  }

  /// Loads paginated campus events.
  Future<InfoEventPage> events({
    String? category,
    String? department,
    int page = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoEventsJson(
        category: category,
        department: department,
        page: page,
      ),
    );
    return InfoEventPage.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Searches campus events via Elasticsearch.
  Future<InfoEventPage> searchEvents({
    required String keyword,
    String scope = 'all',
    int page = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.searchInfoEventsJson(
        keyword: keyword,
        scope: scope,
        page: page,
      ),
    );
    return InfoEventPage.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Loads campus event category and department filter options.
  Future<InfoEventFilters> eventFilters() async {
    final raw = await _sdkCall(() => _handle.infoEventFiltersJson());
    return InfoEventFilters.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Loads full parsed details for one campus event.
  Future<InfoEventDetail> eventDetail(String eventId) async {
    final raw = await _sdkCall(
      () => _handle.infoEventDetailJson(eventId: eventId),
    );
    return InfoEventDetail.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Loads paginated favorited campus events (`past: false` for upcoming).
  Future<InfoEventPage> favoriteEvents({bool past = false, int page = 1}) async {
    final raw = await _sdkCall(
      () => _handle.infoFavoriteEventsJson(past: past, page: page),
    );
    return InfoEventPage.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Adds or removes a campus event favorite.
  Future<void> setEventFavorite(String eventId, {required bool favorited}) =>
      _sdkCall(
        () => _handle.setInfoEventFavorite(
          eventId: eventId,
          favorited: favorited,
        ),
      );

  /// Exports a campus event to RFC 5545 `.ics` calendar text.
  Future<String> exportEventIcs(InfoEventItem event) => _sdkCall(
        () => _handle.exportInfoEventIcs(eventJson: jsonEncode(event.toJson())),
      );

  /// Loads portal app category and department filters.
  Future<PortalAppFilters> portalAppFilters() async {
    final raw = await _sdkCall(() => _handle.infoPortalAppFiltersJson());
    return PortalAppFilters.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Loads all grouped student portal apps.
  Future<List<PortalAppCategoryGroup>> portalAppsAll() async {
    final raw = await _sdkCall(() => _handle.infoPortalAppsAllJson());
    return _decodeList(jsonDecode(raw), PortalAppCategoryGroup.fromJson);
  }

  /// Searches portal apps by keyword.
  Future<List<PortalAppEntry>> searchPortalApps({
    required String keyword,
    int page = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.searchInfoPortalAppsJson(keyword: keyword, page: page),
    );
    return _decodeList(jsonDecode(raw), PortalAppEntry.fromJson);
  }

  /// Adds or removes a portal app favorite.
  Future<void> setPortalAppFavorite(String yyfwId, {required bool favorited}) =>
      _sdkCall(
        () => _handle.setInfoPortalAppFavorite(
          yyfwId: yyfwId,
          favorited: favorited,
        ),
      );

  /// Loads portal search suggestions.
  Future<PortalSearchSuggestions> searchSuggestions({String? query}) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchSuggestionsJson(query: query),
    );
    return PortalSearchSuggestions.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads department service guide units (`xjgfwcx`).
  Future<List<DepartmentGuideUnit>> departmentGuideUnits() async {
    final raw = await _sdkCall(() => _handle.departmentGuideUnitsJson());
    return _decodeList(jsonDecode(raw), DepartmentGuideUnit.fromJson);
  }

  /// Loads department phonebook entries for a given unit code (`dwh`).
  Future<List<DepartmentPhoneEntry>> departmentPhonebook(
    String unitCode,
  ) async {
    final raw = await _sdkCall(
      () => _handle.departmentPhonebookJson(unitCode: unitCode),
    );
    return _decodeList(jsonDecode(raw), DepartmentPhoneEntry.fromJson);
  }

  /// Loads campus headline carousel items.
  Future<List<CampusHeadlineItem>> campusHeadlines() async {
    final raw = await _sdkCall(() => _handle.campusHeadlinesJson());
    return _decodeList(jsonDecode(raw), CampusHeadlineItem.fromJson);
  }

  /// Loads student news channels.
  Future<List<InfoStudentNewsChannel>> studentNewsChannels() async {
    final raw = await _sdkCall(() => _handle.studentNewsChannelsJson());
    return _decodeList(jsonDecode(raw), InfoStudentNewsChannel.fromJson);
  }

  /// Likes or unlikes an INFO news article.
  Future<void> setNewsLike(String xxid, {required bool liked}) =>
      _sdkCall(() => _handle.setInfoNewsLike(xxid: xxid, liked: liked));

  /// Loads the read-only graduate academic progress overview from `zhjw`.
  Future<GraduateProgressOverview> graduateProgressOverview() async {
    final raw = await _sdkCall(() => _handle.graduateProgressOverviewJson());
    return GraduateProgressOverview.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads graduate self-print applications (`'transcript'` or `'enrollment'`).
  Future<List<SelfPrintApplication>> selfPrintApplications(String kind) async {
    final raw = await _sdkCall(
      () => _handle.selfPrintApplicationsJson(kind: kind),
    );
    return _decodeList(jsonDecode(raw), SelfPrintApplication.fromJson);
  }

  /// Loads additional pending workbench todo groups.
  Future<List<InfoWorkbenchTodoGroup>> workbenchTodosMore() async {
    final raw = await _sdkCall(() => _handle.infoWorkbenchTodosMoreJson());
    return _decodeList(jsonDecode(raw), InfoWorkbenchTodoGroup.fromJson);
  }

  /// Loads paginated completed workbench todos.
  Future<InfoWorkbenchDonePage> workbenchTodosDone({int page = 1}) async {
    final raw = await _sdkCall(
      () => _handle.infoWorkbenchTodosDoneJson(page: page),
    );
    return InfoWorkbenchDonePage.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads favorited workbench departments.
  Future<List<InfoFavoriteDepartment>> workbenchFavoriteDepartments() async {
    final raw = await _sdkCall(
      () => _handle.infoWorkbenchFavoriteDepartmentsJson(),
    );
    return _decodeList(jsonDecode(raw), InfoFavoriteDepartment.fromJson);
  }

  /// Clears the server-side INFO workbench todo cache.
  Future<void> clearWorkbenchTodoCache() =>
      _sdkCall(() => _handle.clearInfoWorkbenchTodoCache());

  /// Updates the display order of favorited workbench apps.
  Future<void> updateWorkbenchFavoriteSort(List<String> scids) => _sdkCall(
        () => _handle.updateInfoWorkbenchFavoriteSort(scids: scids),
      );

  /// Loads monthly campus events calendar counts.
  Future<List<InfoEventMonthDay>> eventsMonthCalendar({
    required int year,
    required int month,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoEventsMonthCalendarJson(year: year, month: month),
    );
    return _decodeList(jsonDecode(raw), InfoEventMonthDay.fromJson);
  }

  /// Loads campus events for a specific date (`YYYY-MM-DD`).
  Future<List<InfoEventItem>> eventsDay(String date) async {
    final raw = await _sdkCall(() => _handle.infoEventsDayJson(date: date));
    return _decodeList(jsonDecode(raw), InfoEventItem.fromJson);
  }

  /// Loads paginated subscribed campus events.
  Future<InfoEventPage> subscribedEvents({
    bool past = false,
    int page = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoSubscribedEventsJson(past: past, page: page),
    );
    return InfoEventPage.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Loads saved campus event subscription rules.
  Future<List<InfoEventSubscriptionRule>> eventSubscriptionRules() async {
    final raw = await _sdkCall(
      () => _handle.infoEventSubscriptionRulesJson(),
    );
    return _decodeList(jsonDecode(raw), InfoEventSubscriptionRule.fromJson);
  }

  /// Adds a campus event subscription rule.
  Future<InfoEventWriteResult> addEventSubscription({
    String? categoryCode,
    String? departmentCode,
    String? keyword,
  }) async {
    final raw = await _sdkCall(
      () => _handle.addInfoEventSubscriptionJson(
        categoryCode: categoryCode,
        departmentCode: departmentCode,
        keyword: keyword,
      ),
    );
    return InfoEventWriteResult.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Deletes a campus event subscription rule by ID.
  Future<void> deleteEventSubscription(String ruleId) => _sdkCall(
        () => _handle.deleteInfoEventSubscription(ruleId: ruleId),
      );

  /// Likes or unlikes a campus event.
  Future<void> setEventLike(String eventId, {required bool liked}) => _sdkCall(
        () => _handle.setInfoEventLike(eventId: eventId, liked: liked),
      );

  /// Loads filtered and paginated portal apps.
  Future<List<PortalAppEntry>> portalApps({
    String? categoryCode,
    String? departmentCode,
    String? keyword,
    int page = 1,
    int pageSize = 20,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoPortalAppsJson(
        categoryCode: categoryCode,
        departmentCode: departmentCode,
        keyword: keyword,
        page: page,
        pageSize: pageSize,
      ),
    );
    return _decodeList(jsonDecode(raw), PortalAppEntry.fromJson);
  }

  /// Loads suggested portal apps.
  Future<List<PortalAppEntry>> portalSuggestedApps() async {
    final raw = await _sdkCall(() => _handle.infoPortalSuggestedAppsJson());
    return _decodeList(jsonDecode(raw), PortalAppEntry.fromJson);
  }

  /// Loads the user's favorited portal app IDs.
  Future<List<String>> portalSelfFavoriteAppIds() =>
      _sdkCall(() => _handle.infoPortalSelfFavoriteAppIds());

  /// Likes or unlikes a portal app.
  Future<void> setPortalAppLike(String yyfwId, {required bool liked}) =>
      _sdkCall(
        () => _handle.setInfoPortalAppLike(yyfwId: yyfwId, liked: liked),
      );

  /// Loads unified portal search result counts across categories.
  Future<PortalUnifiedSearchCounts> unifiedSearchCounts(String keyword) async {
    final raw = await _sdkCall(
      () => _handle.infoUnifiedSearchCountsJson(keyword: keyword),
    );
    return PortalUnifiedSearchCounts.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Executes unified portal search.
  Future<PortalUnifiedSearchPage> unifiedSearch({
    required String keyword,
    int page = 1,
    int pageSize = 10,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoUnifiedSearchJson(
        keyword: keyword,
        page: page,
        pageSize: pageSize,
      ),
    );
    return PortalUnifiedSearchPage.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads department service guide items for one unit code.
  Future<List<DepartmentServiceItem>> departmentServiceItems(
    String unitCode,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentServiceItemsJson(unitCode: unitCode),
    );
    return _decodeList(jsonDecode(raw), DepartmentServiceItem.fromJson);
  }

  /// Searches department service guide items by keyword.
  Future<List<DepartmentServiceItem>> searchDepartmentServiceItems(
    String keyword,
  ) async {
    final raw = await _sdkCall(
      () => _handle.searchInfoDepartmentServiceItemsJson(keyword: keyword),
    );
    return _decodeList(jsonDecode(raw), DepartmentServiceItem.fromJson);
  }

  /// Loads INFO home news items for a channel ID.
  Future<List<InfoHomeNewsItem>> homeNews(String channelId) async {
    final raw = await _sdkCall(
      () => _handle.infoHomeNewsJson(channelId: channelId),
    );
    return _decodeList(jsonDecode(raw), InfoHomeNewsItem.fromJson);
  }

  /// Checks whether the current user has liked an INFO news article.
  Future<bool> newsIsLike(String xxid) =>
      _sdkCall(() => _handle.infoNewsIsLike(xxid: xxid));

  /// Downloads an INFO news attachment by file ID.
  Future<InfoDownloadedFile> downloadNewsAttachment(String fileId) =>
      _sdkCall(() async {
        final dto =
            await _handle.downloadInfoNewsAttachment(fileId: fileId);
        return InfoDownloadedFile(
          filename: dto.filename,
          contentType: dto.contentType,
          bytes: dto.bytes,
        );
      });

  /// Downloads a graduate self-print transcript PDF as raw bytes.
  Future<Uint8List> downloadSelfPrintTranscriptPdf(String sqid) => _sdkCall(
        () => _handle.downloadSelfPrintTranscriptPdf(sqid: sqid),
      );

  /// Loads the graduate English transcript (`zhjw`).
  Future<GraduateEnglishTranscript> graduateEnglishTranscript() async {
    final raw = await _sdkCall(
      () => _handle.graduateEnglishTranscriptJson(),
    );
    return GraduateEnglishTranscript.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads the INFO portal user profile (`grjbxx`).
  Future<InfoUserProfile> userProfile() async {
    final raw = await _sdkCall(() => _handle.infoUserProfileJson());
    return InfoUserProfile.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  /// Resolves an INFO portal app roaming URL or `yyfwId` to its target URL.
  Future<String> resolveAppRedirectUrl(String yyfwIdOrRoamingUrl) => _sdkCall(
        () => _handle.resolveInfoAppRedirectUrl(
          yyfwIdOrRoamingUrl: yyfwIdOrRoamingUrl,
        ),
      );

  /// Loads 师生综合服务大厅 aggregate counts (`queryServiceCount`).
  Future<InfoServiceHallCount> serviceHallCount() async {
    final raw = await _sdkCall(() => _handle.infoServiceHallCountJson());
    return InfoServiceHallCount.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads a paginated & filtered 师生综合服务大厅 service list (`queryServiceList`).
  Future<InfoServiceHallPage> serviceHallList({
    int currentPage = 1,
    int perPageNum = 10,
    String? keyword,
    String? roleCode,
    String? businessTypeCode,
    String? handlingModeCode,
    String? departmentCode,
    String? orderBy,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoServiceHallListJson(
        currentPage: currentPage,
        perPageNum: perPageNum,
        keyword: keyword,
        roleCode: roleCode,
        businessTypeCode: businessTypeCode,
        handlingModeCode: handlingModeCode,
        departmentCode: departmentCode,
        orderBy: orderBy,
      ),
    );
    return InfoServiceHallPage.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads 师生综合服务大厅 filter dictionaries (`queryServiceInitCode`).
  Future<InfoServiceHallInitCodes> serviceHallInitCodes() async {
    final raw = await _sdkCall(() => _handle.infoServiceHallInitCodesJson());
    return InfoServiceHallInitCodes.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads common 师生综合服务大厅 items (`queryCommonServiceList`).
  Future<List<InfoServiceHallItem>> serviceHallCommonList() async {
    final raw = await _sdkCall(() => _handle.infoServiceHallCommonListJson());
    return _decodeList(jsonDecode(raw), InfoServiceHallItem.fromJson);
  }

  /// Loads the user's favorited 师生综合服务大厅 items (`queryFavoritesServiceList`).
  Future<List<InfoServiceHallItem>> serviceHallFavoritesList() async {
    final raw = await _sdkCall(
      () => _handle.infoServiceHallFavoritesListJson(),
    );
    return _decodeList(jsonDecode(raw), InfoServiceHallItem.fromJson);
  }

  /// Loads a portal application's description (`getYyfwjs?yyfwid=...`).
  Future<InfoPortalAppDescription> portalAppDescription(String yyfwId) async {
    final raw = await _sdkCall(
      () => _handle.infoPortalAppDescriptionJson(yyfwId: yyfwId),
    );
    return InfoPortalAppDescription.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads the user's recent portal search history (`getSearchData`).
  Future<InfoPortalSearchHistory> portalSearchHistory() async {
    final raw = await _sdkCall(() => _handle.infoPortalSearchHistoryJson());
    return InfoPortalSearchHistory.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Loads the portal app category & responsible department filter tree (`getYwlbAndFzbm?sbsp=p`).
  Future<InfoPortalFilterTree> portalFilterTree() async {
    final raw = await _sdkCall(() => _handle.infoPortalFilterTreeJson());
    return InfoPortalFilterTree.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  /// Builds the validated canonical detail URL for a 师生综合服务大厅 item (`sxid`).
  Future<String> serviceHallDetailUrl(String sxid) => _sdkCall(
        () => native.infoServiceHallDetailUrl(sxid: sxid),
      );

  // -------------------------------------------------------------------------
  // Wave 1 Extended INFO News, Events, Portal Apps, Service Hall, Workbench,
  // Department Sub-Sites, and ZHJW Extras
  // -------------------------------------------------------------------------

  /// Loads AI translation for an INFO news article (`xxid`).
  Future<Map<String, dynamic>> aiTranslateNews(String xxid) async {
    final raw = await _sdkCall(
      () => _handle.infoNewsAiTranslateJson(xxid: xxid),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads INFO news department filter options for channel `lmid`.
  Future<List<Map<String, dynamic>>> newsDepartments(String lmid) async {
    final raw = await _sdkCall(
      () => _handle.infoNewsDepartmentsJson(lmid: lmid),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads INFO news subcategory filter options for channel `lmid`.
  Future<List<Map<String, dynamic>>> newsSubcategories(String lmid) async {
    final raw = await _sdkCall(
      () => _handle.infoNewsSubcategoriesJson(lmid: lmid),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads INFO news banner items (optionally filtered by `lmid`).
  Future<List<Map<String, dynamic>>> newsBanner({String? lmid}) async {
    final raw = await _sdkCall(() => _handle.infoNewsBannerJson(lmid: lmid));
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads recent INFO news (`oType`, 1-indexed `page`, `pageSize`).
  Future<Map<String, dynamic>> recentNews({
    String oType = 'all',
    int page = 1,
    int pageSize = 20,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoRecentNewsJson(
        oType: oType,
        page: page,
        pageSize: pageSize,
      ),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads batch INFO news image/video media metadata for `xxids`.
  Future<List<Map<String, dynamic>>> newsMedia(List<String> xxids) async {
    final raw = await _sdkCall(() => _handle.infoNewsMediaJson(xxids: xxids));
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads the INFO events week calendar around `dateStr` (`YYYY-MM-DD`).
  Future<List<Map<String, dynamic>>> eventWeekCalendar(String dateStr) async {
    final raw = await _sdkCall(
      () => _handle.infoEventWeekCalendarJson(dateStr: dateStr),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Resolves an INFO event attachment download URL (`wjid`).
  Future<Map<String, dynamic>> eventAttachmentUrl(String wjid) async {
    final raw = await _sdkCall(
      () => _handle.infoEventAttachmentUrlJson(wjid: wjid),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads batch INFO event media metadata for `hdrcIds`.
  Future<List<Map<String, dynamic>>> eventMedia(List<String> hdrcIds) async {
    final raw = await _sdkCall(
      () => _handle.infoEventMediaJson(hdrcIds: hdrcIds),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads favorited INFO events for a specific day (`YYYY-MM-DD`).
  Future<List<InfoEventItem>> favoriteEventsByDay(String day) async {
    final raw = await _sdkCall(
      () => _handle.infoFavoriteEventsByDayJson(day: day),
    );
    return _decodeList(jsonDecode(raw), InfoEventItem.fromJson);
  }

  /// Loads favorited INFO events for a specific month (`YYYY-MM`).
  Future<List<InfoEventItem>> favoriteEventsByMonth(String month) async {
    final raw = await _sdkCall(
      () => _handle.infoFavoriteEventsByMonthJson(month: month),
    );
    return _decodeList(jsonDecode(raw), InfoEventItem.fromJson);
  }

  /// Loads recommended INFO portal apps.
  Future<List<PortalAppEntry>> recommendedApps() async {
    final raw = await _sdkCall(() => _handle.infoRecommendedAppsJson());
    return _decodeList(jsonDecode(raw), PortalAppEntry.fromJson);
  }

  /// Loads hot/popular INFO portal apps.
  Future<List<PortalAppEntry>> hotApps() async {
    final raw = await _sdkCall(() => _handle.infoHotAppsJson());
    return _decodeList(jsonDecode(raw), PortalAppEntry.fromJson);
  }

  /// Loads hot INFO portal apps for department `dwnm`.
  Future<List<PortalAppEntry>> deptHotApps(String dwnm) async {
    final raw = await _sdkCall(() => _handle.infoDeptHotAppsJson(dwnm: dwnm));
    return _decodeList(jsonDecode(raw), PortalAppEntry.fromJson);
  }

  /// Loads the authenticated user's liked INFO portal app IDs.
  Future<List<String>> selfLikedApps() =>
      _sdkCall(() => _handle.infoSelfLikedApps());

  /// Records a portal search history keyword.
  Future<Map<String, dynamic>> recordSearchHistory(String keyword) async {
    final raw = await _sdkCall(
      () => _handle.infoRecordSearchHistoryJson(keyword: keyword),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads 师生综合服务大厅 search autocomplete tips for `query`.
  Future<List<Map<String, dynamic>>> serviceSearchTips(String query) async {
    final raw = await _sdkCall(
      () => _handle.infoServiceSearchTipsJson(query: query),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads 师生综合服务大厅 responsible departments.
  Future<List<Map<String, dynamic>>> serviceDepartments() async {
    final raw = await _sdkCall(() => _handle.infoServiceDepartmentsJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads 师生综合服务大厅 notices.
  Future<List<Map<String, dynamic>>> serviceHallNotices() async {
    final raw = await _sdkCall(() => _handle.infoServiceHallNoticesJson());
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Updates an INFO workbench profile preference (`key`, `value`).
  Future<void> setProfilePreference({
    required String key,
    required String value,
  }) =>
      _sdkCall(
        () => _handle.infoSetProfilePreference(key: key, value: value),
      );

  /// Updates the INFO portal UI language (`lang`, e.g. `"zh"` or `"en"`).
  Future<void> setPortalLanguage(String lang) =>
      _sdkCall(() => _handle.infoSetPortalLanguage(lang: lang));

  /// Loads the INFO workbench common services list.
  Future<List<InfoWorkbenchApp>> commonServicesList() async {
    final raw = await _sdkCall(() => _handle.infoCommonServicesListJson());
    return _decodeList(jsonDecode(raw), InfoWorkbenchApp.fromJson);
  }

  /// Loads INFO department sub-site overview info (`code`).
  Future<Map<String, dynamic>> departmentInfo(String code) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentInfoJson(code: code),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads INFO department sub-site banner rotations (`code`).
  Future<List<Map<String, dynamic>>> departmentRotations(String code) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentRotationsJson(code: code),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Loads INFO department sub-site news/service columns (`dwh`).
  Future<List<Map<String, dynamic>>> departmentColumns(String dwh) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentColumnsJson(dwh: dwh),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Checks whether a department (`code`) is favorited on INFO.
  Future<bool> isDepartmentFavorite(String code) =>
      _sdkCall(() => _handle.infoDepartmentIsFavorite(code: code));

  /// Adds a department (`code`) to INFO favorites.
  Future<Map<String, dynamic>> addDepartmentFavorite(String code) async {
    final raw = await _sdkCall(
      () => _handle.infoAddDepartmentFavoriteJson(code: code),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Removes a department (`code`) from INFO favorites.
  Future<Map<String, dynamic>> removeDepartmentFavorite(String code) async {
    final raw = await _sdkCall(
      () => _handle.infoRemoveDepartmentFavoriteJson(code: code),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads all completed grades from `zhjw`.
  Future<Map<String, dynamic>> allCompletedGrades() async {
    final raw = await _sdkCall(() => _handle.infoAllCompletedGradesJson());
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads student academic status info (`学籍信息`) from `zhjw`.
  Future<Map<String, dynamic>> studentStatusInfo() async {
    final raw = await _sdkCall(() => _handle.infoStudentStatusInfoJson());
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads the student's ID photo bytes and content type from `zhjw`.
  Future<InfoDownloadedFile> studentPhotoBytes() async {
    final dto = await _sdkCall(() => _handle.infoStudentPhotoBytes());
    return InfoDownloadedFile(
      filename: dto.filename,
      contentType: dto.contentType,
      bytes: dto.bytes,
    );
  }

  /// Loads teacher open office hours (`师生开放交流时间`) from `zhjw`.
  Future<Map<String, dynamic>> openOfficeHours() async {
    final raw = await _sdkCall(() => _handle.infoOpenOfficeHoursJson());
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads CET-4/6 admission ticket info (`四六级准考证`) from `zhjw`.
  Future<Map<String, dynamic>> cetTicketInfo() async {
    final raw = await _sdkCall(() => _handle.infoCetTicketInfoJson());
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads major training plan (`专业培养方案`) from `zhjw`.
  Future<Map<String, dynamic>> majorTrainingPlan() async {
    final raw = await _sdkCall(() => _handle.infoMajorTrainingPlanJson());
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads thesis blind/peer review status (`论文评阅状态`) from `zhjw`.
  Future<Map<String, dynamic>> thesisReviewStatus() async {
    final raw = await _sdkCall(() => _handle.infoThesisReviewStatusJson());
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads thesis defense schedule & committee info (`论文答辩信息`) from `zhjw`.
  Future<Map<String, dynamic>> thesisDefenseInfo() async {
    final raw = await _sdkCall(() => _handle.infoThesisDefenseInfoJson());
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads graduation pre-application status (`毕业预申请状态`) from `zhjw`.
  Future<Map<String, dynamic>> graduationPreApplyStatus() async {
    final raw = await _sdkCall(
      () => _handle.infoGraduationPreApplyStatusJson(),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads graduation clearance checklist status (`离校手续状态`) from `zhjw`.
  Future<Map<String, dynamic>> graduationClearanceStatus() async {
    final raw = await _sdkCall(
      () => _handle.infoGraduationClearanceStatusJson(),
    );
    return _decodeJsonMap(jsonDecode(raw));
  }

  /// Loads read-only degree application checklist (`学位申报检查单`) from `zhjw`.
  Future<DegreeApplicationChecklist> degreeApplicationChecklist() async {
    final raw = await _sdkCall(
      () => _handle.infoDegreeApplicationChecklistJson(),
    );
    return DegreeApplicationChecklist.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  // -------------------------------------------------------------------------
  // Wave 2 INFO Portal P1 Native Endpoints
  // -------------------------------------------------------------------------

  /// Loads structured service hall item guide detail (`getYfbDetail`).
  Future<InfoServiceHallDetail> serviceHallDetail(String sxid) async {
    final raw = await _sdkCall(
      () => _handle.infoServiceHallDetailJson(sxid: sxid),
    );
    return InfoServiceHallDetail.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Searches service hall items by keyword (`POST /b/service/yzs_sxb/searchService`).
  Future<InfoServiceHallPage> searchServiceHall(
    String keyword, {
    int page = 1,
    int rows = 20,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoServiceHallSearchJson(
        keyword: keyword,
        page: page,
        rows: rows,
      ),
    );
    return InfoServiceHallPage.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Adds or removes a service hall item from user favorites.
  Future<void> setServiceHallFavorite(
    String sxid, {
    required bool favorite,
  }) async {
    await _sdkCall(
      () => _handle.infoServiceHallSetFavorite(sxid: sxid, favorite: favorite),
    );
  }

  /// Downloads a service hall attachment file (`/b/info/wj/download/{wjid}`).
  Future<InfoDownloadedFile> downloadServiceHallFile(String wjid) async {
    final dto = await _sdkCall(
      () => _handle.infoServiceHallDownloadFile(wjid: wjid),
    );
    return InfoDownloadedFile(
      filename: dto.filename,
      contentType: dto.contentType,
      bytes: dto.bytes,
    );
  }

  /// Resolves a service hall department short/full name (`queryDwmc/{dwh}`).
  Future<String> serviceDepartmentName(String dwh) async {
    return _sdkCall(() => _handle.infoServiceDepartmentName(dwh: dwh));
  }

  /// Edits an existing INFO subscription condition (`editSubscribeCondition`).
  Future<void> editSubscribeCondition({
    required String ruleId,
    required String moduleId,
    required String dygz,
  }) async {
    await _sdkCall(
      () => _handle.infoEditSubscribeCondition(
        ruleId: ruleId,
        moduleId: moduleId,
        dygz: dygz,
      ),
    );
  }

  /// Loads the authenticated user's IC card photo bytes from INFO workbench.
  Future<InfoDownloadedFile> icCardPictureBytes() async {
    final dto = await _sdkCall(() => _handle.infoIcCardPictureBytes());
    return InfoDownloadedFile(
      filename: dto.filename,
      contentType: dto.contentType,
      bytes: dto.bytes,
    );
  }

  /// Loads grouped favorite apps (`lx=1`) from INFO workbench.
  Future<List<InfoWorkbenchApp>> favoriteAppsGrouped() async {
    final raw = await _sdkCall(() => _handle.infoFavoriteAppsGroupedJson());
    return _decodeList(jsonDecode(raw), InfoWorkbenchApp.fromJson);
  }

  /// Checks whether a campus event is liked (`isLike/hdrc/{id}`).
  Future<bool> eventIsLike(String eventId) async {
    return _sdkCall(() => _handle.infoEventIsLike(eventId: eventId));
  }

  /// Translates a campus event description via AI (`hdrcTranslate`).
  Future<String> eventAiTranslate(String eventId) async {
    return _sdkCall(() => _handle.infoEventAiTranslate(eventId: eventId));
  }

  /// Loads batch plain-text summaries for event IDs (`getHdNr`).
  Future<Map<String, String>> eventSummaries(List<String> eventIds) async {
    final raw = await _sdkCall(
      () => _handle.infoEventSummariesJson(eventIds: eventIds),
    );
    final decoded = _decodeJsonMap(jsonDecode(raw));
    return decoded.map((k, v) => MapEntry(k, v?.toString() ?? ''));
  }

  /// Loads child subcategories for a news subcategory (`lmxxflb/getChild`).
  Future<List<Map<String, dynamic>>> newsSubcategoryChildren(
    String parentId,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoNewsSubcategoryChildrenJson(parentId: parentId),
    );
    final decoded = jsonDecode(raw);
    if (decoded is! List<dynamic>) return const <Map<String, dynamic>>[];
    return decoded.whereType<Map<String, dynamic>>().toList(growable: false);
  }

  /// Loads batch focus/favorite status for news IDs (`getXnzxFocus`).
  Future<Map<String, bool>> newsFocusStatus(List<String> xxids) async {
    final raw = await _sdkCall(
      () => _handle.infoNewsFocusStatusJson(xxids: xxids),
    );
    return _decodeBoolPairList(jsonDecode(raw));
  }

  /// Loads batch top/pinned status for news IDs (`getXxIsTop`).
  Future<Map<String, bool>> newsTopStatus(List<String> xxids) async {
    final raw = await _sdkCall(
      () => _handle.infoNewsTopStatusJson(xxids: xxids),
    );
    return _decodeBoolPairList(jsonDecode(raw));
  }

  /// Loads batch plain-text summaries for news IDs (`getXnzxNr`).
  Future<Map<String, String>> newsSummaries(List<String> xxids) async {
    final raw = await _sdkCall(
      () => _handle.infoNewsSummariesJson(xxids: xxids),
    );
    return _decodeStringPairList(jsonDecode(raw));
  }

  /// Loads secondary subcategories for a portal app category (`getEjfl`).
  Future<List<PortalAppCategoryOption>> portalAppSubcategories(
    String categoryCode,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoPortalAppSubcategoriesJson(categoryCode: categoryCode),
    );
    return _decodeList(jsonDecode(raw), PortalAppCategoryOption.fromJson);
  }

  /// Loads responsible departments for a portal app category (`getFzbmListByYwlb`).
  Future<List<PortalAppDepartmentOption>> portalAppDepartmentsByCategory(
    String categoryCode,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoPortalAppDepartmentsByCategoryJson(
        categoryCode: categoryCode,
      ),
    );
    return _decodeList(jsonDecode(raw), PortalAppDepartmentOption.fromJson);
  }

  /// Loads the portal application menu list (`getAppMenuList`).
  Future<List<PortalAppCategoryGroup>> portalAppMenuList() async {
    final raw = await _sdkCall(() => _handle.infoPortalAppMenuListJson());
    return _decodeList(jsonDecode(raw), PortalAppCategoryGroup.fromJson);
  }

  /// Searches personal applications (`personal/getYyfw`).
  Future<List<PortalAppEntry>> searchPersonalApps(String keyword) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchPersonalAppsJson(keyword: keyword),
    );
    return _decodeList(jsonDecode(raw), PortalAppEntry.fromJson);
  }

  /// Searches personal favorite departments (`personal/getFavoriteDw`).
  Future<List<PortalAppDepartmentOption>> searchPersonalFavoriteDepartments(
    String keyword,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchPersonalFavoriteDepartmentsJson(keyword: keyword),
    );
    return _decodeList(jsonDecode(raw), PortalAppDepartmentOption.fromJson);
  }

  /// Loads the canonical 72-unit Tsinghua department directory.
  Future<List<DepartmentDirectoryEntry>> departmentDirectory() async {
    final raw = await _sdkCall(() => _handle.infoDepartmentDirectoryJson());
    return _decodeList(jsonDecode(raw), DepartmentDirectoryEntry.fromJson);
  }

  // -------------------------------------------------------------------------
  // Wave 2 Full INFO Portal Client Methods (47 Methods)
  // -------------------------------------------------------------------------

  /// Loads filtered unified search counts across news, events, services, and personal items.
  Future<PortalUnifiedSearchCounts> unifiedSearchCountsFiltered(
    String keyword, {
    String? fbdw,
    String? searchType,
    bool? matchExact,
    String? dwnm,
    String? dateType,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoUnifiedSearchCountsFilteredJson(
        keyword: keyword,
        fbdw: fbdw,
        searchType: searchType,
        matchExact: matchExact,
        dwnm: dwnm,
        dateType: dateType,
      ),
    );
    return PortalUnifiedSearchCounts.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads all university administration (`xjgfwxx`) departments.
  Future<List<XjgDepartmentSummary>> xjgDepartments() async {
    final raw = await _sdkCall(() => _handle.infoXjgDepartmentsJson());
    return _decodeList(jsonDecode(raw), XjgDepartmentSummary.fromJson);
  }

  /// Loads detailed university administration department guide (`xjgfwxx`).
  Future<XjgDepartmentDetail> xjgDepartmentDetail(String dwbh) async {
    final raw = await _sdkCall(
      () => _handle.infoXjgDepartmentDetailJson(dwbh: dwbh),
    );
    return XjgDepartmentDetail.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads university administration department staff directory (`xjgfwxx`).
  Future<XjgDepartmentDirectory> xjgDepartmentDirectory(String dwbh) async {
    final raw = await _sdkCall(
      () => _handle.infoXjgDepartmentDirectoryJson(dwbh: dwbh),
    );
    return XjgDepartmentDirectory.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Searches university administration service guide (`xjgfwxx`).
  Future<XjgServiceSearchResult> searchXjgServices(String condition) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchXjgServicesJson(condition: condition),
    );
    return XjgServiceSearchResult.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads read-only INFO meeting rooms list.
  Future<InfoMeetingRoomList> infoMeetingRooms() async {
    final raw = await _sdkCall(() => _handle.infoMeetingRoomsJson());
    return InfoMeetingRoomList.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads read-only INFO meeting rooms list with query parameters.
  Future<InfoMeetingRoomList> infoMeetingRoomsWithQuery(
    Map<String, String> query,
  ) async {
    final pairs = query.entries.map((e) => (e.key, e.value)).toList();
    final raw = await _sdkCall(
      () => _handle.infoMeetingRoomsWithQueryJson(query: pairs),
    );
    return InfoMeetingRoomList.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads the graduate personal study plan (`个人培养计划`).
  Future<GraduatePersonalPlan> graduatePersonalPlan() async {
    final raw = await _sdkCall(() => _handle.infoGraduatePersonalPlanJson());
    return GraduatePersonalPlan.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads the official INFO school calendar article & notices.
  Future<OfficialSchoolCalendarInfo> officialInfoSchoolCalendar() async {
    final raw = await _sdkCall(() => _handle.infoOfficialSchoolCalendarJson());
    return OfficialSchoolCalendarInfo.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Returns total matching portal application count for a filter query.
  Future<int> portalAppSize({
    List<String> categoryCodes = const <String>[],
    List<String> departmentCodes = const <String>[],
    List<String> subcategoryCodes = const <String>[],
    String? roleCode,
    String? keyword,
    int currentPage = 1,
    int? pageSize,
    String? order,
  }) async {
    final count = await _sdkCall(
      () => _handle.infoPortalAppSize(
        categoryCodes: categoryCodes,
        departmentCodes: departmentCodes,
        subcategoryCodes: subcategoryCodes,
        roleCode: roleCode,
        keyword: keyword,
        currentPage: currentPage,
        pageSize: pageSize,
        order: order,
      ),
    );
    return count.toInt();
  }

  /// Loads detailed portal app info (`getYyfwInfo`).
  Future<PortalAppDetailInfo> portalAppDetailInfo(String yyfwId) async {
    final raw = await _sdkCall(
      () => _handle.infoPortalAppDetailInfoJson(yyfwId: yyfwId),
    );
    return PortalAppDetailInfo.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Checks whether the current INFO portal session is logged in.
  Future<bool> checkPortalLogin() =>
      _sdkCall(() => _handle.infoCheckPortalLogin());

  /// Loads common portal apps grouped by category (`ywlbm`).
  Future<List<PortalAppCategoryGroup>> commonAppsByCategory(
    String ywlbm,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoCommonAppsByCategoryJson(ywlbm: ywlbm),
    );
    return _decodeList(jsonDecode(raw), PortalAppCategoryGroup.fromJson);
  }

  /// Submits service hall guide feedback (`good`, `okay`, `complex`, `improve`, `other`).
  Future<void> submitServiceHallFeedback(
    String sxid, {
    required String rating,
    String? comment,
  }) =>
      _sdkCall(
        () => _handle.infoServiceHallSubmitFeedback(
          sxid: sxid,
          rating: rating,
          comment: comment,
        ),
      );

  /// Records a service hall detail view log entry.
  Future<void> recordServiceHallDetailLog(
    String sxid, {
    String? url,
    String? reqtype,
  }) =>
      _sdkCall(
        () => _handle.infoServiceHallRecordDetailLog(
          sxid: sxid,
          url: url,
          reqtype: reqtype,
        ),
      );

  /// Resolves online launch / roaming details for a service hall app (`yyfwId`).
  Future<InfoServiceHallOnlineLaunch> resolveServiceHallOnlineLaunch(
    String yyfwId,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoServiceHallResolveOnlineLaunchJson(yyfwId: yyfwId),
    );
    return InfoServiceHallOnlineLaunch.fromJson(
      _decodeJsonMap(jsonDecode(raw)),
    );
  }

  /// Loads a flat list of campus events for a month (`YYYY-MM`) with optional filters.
  Future<List<InfoEventItem>> eventsMonthFlat(
    String month, {
    String? cjf,
    String? categoryCode,
    String? departmentCode,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoEventsMonthFlatJson(
        month: month,
        cjf: cjf,
        categoryCode: categoryCode,
        departmentCode: departmentCode,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoEventItem.fromJson);
  }

  /// Loads subscribable campus event categories, optionally filtered by department code.
  Future<List<InfoEventCategoryOption>> subscribeEventTypes({
    String? departmentCode,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoSubscribeEventTypesJson(departmentCode: departmentCode),
    );
    return _decodeList(jsonDecode(raw), InfoEventCategoryOption.fromJson);
  }

  /// Loads subscribable campus event publishing units, optionally filtered by category code.
  Future<List<InfoEventDepartmentOption>> subscribeEventUnits({
    String? categoryCode,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoSubscribeEventUnitsJson(categoryCode: categoryCode),
    );
    return _decodeList(jsonDecode(raw), InfoEventDepartmentOption.fromJson);
  }

  /// Loads hot tags for campus event subscriptions.
  Future<List<String>> eventHotTags({String? categoryCode}) => _sdkCall(
        () => _handle.infoEventHotTags(categoryCode: categoryCode),
      );

  /// Edits an existing campus event subscription rule (`dyid`).
  Future<InfoEventWriteResult> editEventSubscription(
    String dyid, {
    String? categoryCode,
    String? departmentCode,
    String? keyword,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoEditEventSubscriptionJson(
        dyid: dyid,
        categoryCode: categoryCode,
        departmentCode: departmentCode,
        keyword: keyword,
      ),
    );
    return InfoEventWriteResult.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads student news main columns (`lmids`).
  Future<List<InfoNewsColumnItem>> studentMainColumns(
    List<String> lmids,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoStudentMainColumnsJson(lmids: lmids),
    );
    return _decodeList(jsonDecode(raw), InfoNewsColumnItem.fromJson);
  }

  /// Loads student news right-rail sections for a column (`lmid`).
  Future<List<InfoNewsStudentRightItem>> studentRightSections(
    String lmid,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoStudentRightSectionsJson(lmid: lmid),
    );
    return _decodeList(jsonDecode(raw), InfoNewsStudentRightItem.fromJson);
  }

  /// Loads subscribable news departments for a given column (`lmid`).
  Future<List<InfoNewsDepartmentOption>> subscribeDepartmentsByColumn(
    String lmid,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSubscribeDepartmentsByColumnJson(lmid: lmid),
    );
    return _decodeList(jsonDecode(raw), InfoNewsDepartmentOption.fromJson);
  }

  /// Loads subscribable news columns for a given department (`dwh`).
  Future<List<InfoNewsColumnItem>> subscribeColumnsByDepartment(
    String dwh,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSubscribeColumnsByDepartmentJson(dwh: dwh),
    );
    return _decodeList(jsonDecode(raw), InfoNewsColumnItem.fromJson);
  }

  /// Loads today's office notices (`今日办公通知`).
  Future<List<InfoNewsTodayOfficeNotice>> todayOfficeNotices() async {
    final raw = await _sdkCall(() => _handle.infoTodayOfficeNoticesJson());
    return _decodeList(jsonDecode(raw), InfoNewsTodayOfficeNotice.fromJson);
  }

  /// Submits feedback on an INFO AI translation.
  /// Returns `'accepted'`, `'refused'`, `'login_required'`, or `'unrecognized'`.
  Future<String> submitAiTranslateFeedback(
    String ywid, {
    required String results,
    String? suggestion,
  }) =>
      _sdkCall(
        () => _handle.infoSubmitAiTranslateFeedback(
          ywid: ywid,
          results: results,
          suggestion: suggestion,
        ),
      );

  /// Loads the workbench favorite news preview list.
  Future<List<InfoWorkbenchNewsPreviewItem>>
      workbenchFavoriteNewsPreview() async {
    final raw = await _sdkCall(
      () => _handle.infoWorkbenchFavoriteNewsPreviewJson(),
    );
    return _decodeList(
      jsonDecode(raw),
      InfoWorkbenchNewsPreviewItem.fromJson,
    );
  }

  /// Loads the workbench subscribed news preview list.
  Future<List<InfoWorkbenchNewsPreviewItem>>
      workbenchSubscribedNewsPreview() async {
    final raw = await _sdkCall(
      () => _handle.infoWorkbenchSubscribedNewsPreviewJson(),
    );
    return _decodeList(
      jsonDecode(raw),
      InfoWorkbenchNewsPreviewItem.fromJson,
    );
  }

  /// Loads the workbench favorite event count for `window` (`'future'` or `'past'`).
  Future<int> workbenchFavoriteEventCount({String window = 'future'}) async {
    final count = await _sdkCall(
      () => _handle.infoWorkbenchFavoriteEventCount(window: window),
    );
    return count.toInt();
  }

  /// Loads the workbench subscribed events preview list.
  Future<List<InfoWorkbenchEventPreviewItem>>
      workbenchSubscribedEventsPreview() async {
    final raw = await _sdkCall(
      () => _handle.infoWorkbenchSubscribedEventsPreviewJson(),
    );
    return _decodeList(
      jsonDecode(raw),
      InfoWorkbenchEventPreviewItem.fromJson,
    );
  }

  /// Loads unified search aggregate hit counts across all scopes.
  Future<InfoSearchAllSumSize> searchAllSumSize(InfoSearchQuery query) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchAllSumSizeJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return InfoSearchAllSumSize.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads unified search facet buckets for campus news (`XNZX`) types.
  Future<List<InfoSearchFacetBucket>> searchFacetsXnzxTypes(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsXnzxTypesJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Loads unified search facet buckets for campus news (`XNZX`) departments.
  Future<List<InfoSearchFacetBucket>> searchFacetsXnzxDepartments(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsXnzxDepartmentsJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Loads unified search facet buckets for campus events (`HDRC`) types.
  Future<List<InfoSearchFacetBucket>> searchFacetsHdrcTypes(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsHdrcTypesJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Loads unified search facet buckets for campus events (`HDRC`) departments.
  Future<List<InfoSearchFacetBucket>> searchFacetsHdrcDepartments(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsHdrcDepartmentsJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Loads unified search facet buckets for portal apps (`YYFW`) types.
  Future<List<InfoSearchFacetBucket>> searchFacetsYyfwTypes(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsYyfwTypesJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Loads unified search facet buckets for portal apps (`YYFW`) departments.
  Future<List<InfoSearchFacetBucket>> searchFacetsYyfwDepartments(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsYyfwDepartmentsJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Loads unified search facet buckets for personal scope types.
  Future<List<InfoSearchFacetBucket>> searchFacetsPersonalTypes(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsPersonalTypesJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Loads unified search facet buckets for personal scope departments.
  Future<List<InfoSearchFacetBucket>> searchFacetsPersonalDepartments(
    InfoSearchQuery query,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoSearchFacetsPersonalDepartmentsJson(
        keyword: query.keyword,
        matchExact: query.matchExact,
        searchType: query.searchType,
        sortByTime: query.sortByTime,
        departmentName: query.departmentName,
        departmentCode: query.departmentCode,
        currentPage: query.currentPage,
      ),
    );
    return _decodeList(jsonDecode(raw), InfoSearchFacetBucket.fromJson);
  }

  /// Sets the INFO portal homepage preference (`'my_workbench'`/`'wdgzt'`, `'student_services'`/`'xsyyfw'`, `'default'`/`'1'`, or custom).
  Future<void> setHomepagePreference(String homepage) =>
      _sdkCall(() => _handle.infoSetHomepagePreference(homepage: homepage));

  /// Resolves a department sub-site route ID or URL.
  Future<DepartmentRouteResolution> resolveDepartmentRoute(
    String routeIdOrUrl,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoResolveDepartmentRouteJson(
        routeIdOrUrl: routeIdOrUrl,
      ),
    );
    return DepartmentRouteResolution.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads a department sub-site template (`code`).
  Future<DepartmentTemplate> departmentTemplate(String code) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentTemplateJson(code: code),
    );
    return DepartmentTemplate.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads department sub-site sidebar links for article IDs (`xxids`).
  Future<List<DepartmentSidebarLink>> departmentSidebarLinks(
    List<String> xxids,
  ) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentSidebarLinksJson(xxids: xxids),
    );
    return _decodeList(jsonDecode(raw), DepartmentSidebarLink.fromJson);
  }

  /// Loads articles for a department sub-site column.
  Future<List<DepartmentColumnArticle>> departmentColumnArticles({
    required String code,
    required String lmid,
    required String lmmc,
    required String dwh,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentColumnArticlesJson(
        code: code,
        lmid: lmid,
        lmmc: lmmc,
        dwh: dwh,
      ),
    );
    return _decodeList(jsonDecode(raw), DepartmentColumnArticle.fromJson);
  }

  /// Loads a paginated department sub-site news list.
  Future<DepartmentNewsPage> departmentNewsPage(
    String code, {
    String? lmid,
    int currentPage = 1,
    int length = 20,
    String? xxflid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentNewsPageJson(
        code: code,
        lmid: lmid,
        currentPage: currentPage,
        length: length,
        xxflid: xxflid,
      ),
    );
    return DepartmentNewsPage.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }

  /// Loads a paginated department sub-site apps list.
  Future<DepartmentAppsPage> departmentAppsPage(
    String code, {
    int currentPage = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.infoDepartmentAppsPageJson(
        code: code,
        currentPage: currentPage,
      ),
    );
    return DepartmentAppsPage.fromJson(_decodeJsonMap(jsonDecode(raw)));
  }
}

/// Window badge displayed on a service hall guide.
class ServiceHallWindowBadge {
  const ServiceHallWindowBadge({
    required this.area,
    this.windowCode,
  });

  factory ServiceHallWindowBadge.fromJson(Map<String, dynamic> json) =>
      ServiceHallWindowBadge(
        area: json['area'] as String? ?? '',
        windowCode: json['window_code'] as String?,
      );

  final String area;
  final String? windowCode;
}

/// One processing step inside a structured service hall guide.
class InfoServiceHallDetailStep {
  const InfoServiceHallDetailStep({
    required this.stepOrder,
    required this.title,
    this.id,
    this.description,
    this.department,
    this.englishTitle,
    this.englishDescription,
  });

  factory InfoServiceHallDetailStep.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallDetailStep(
        id: json['id'] as String?,
        stepOrder: (json['order'] as num?)?.toInt() ??
            (json['step_order'] as num?)?.toInt() ??
            0,
        title: json['title'] as String? ?? '',
        description: json['description'] as String?,
        department: json['department'] as String?,
        englishTitle: json['english_title'] as String?,
        englishDescription: json['english_description'] as String?,
      );

  final String? id;
  final int stepOrder;
  final String title;
  final String? description;
  final String? department;
  final String? englishTitle;
  final String? englishDescription;
}

/// One downloadable attachment inside a structured service hall guide.
class InfoServiceHallAttachment {
  const InfoServiceHallAttachment({
    required this.fileId,
    required this.name,
    this.downloadPath,
    this.downloadUrl,
    this.previewUrl,
    this.category,
    this.kind,
    this.externalUrl,
  });

  factory InfoServiceHallAttachment.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallAttachment(
        fileId: json['file_id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        downloadPath:
            json['download_path'] as String? ?? json['download_url'] as String?,
        downloadUrl:
            json['download_url'] as String? ?? json['download_path'] as String?,
        previewUrl: json['preview_url'] as String?,
        category: _decodeEnumOrString(json['category']),
        kind: _decodeEnumOrString(json['kind']),
        externalUrl: json['external_url'] as String?,
      );

  final String fileId;
  final String name;
  final String? downloadPath;
  final String? downloadUrl;
  final String? previewUrl;
  final String? category;
  final String? kind;
  final String? externalUrl;
}

/// Structured service hall guide detail returned by `getYfbDetail`.
class InfoServiceHallDetail {
  InfoServiceHallDetail({
    required this.id,
    required this.title,
    this.code,
    this.englishName,
    this.departmentName,
    this.departmentCode,
    this.serviceType,
    this.handlingMode,
    this.contactPhone,
    this.contactLocation,
    List<ServiceHallWindowBadge> windowBadges = const [],
    this.workingHours,
    this.legalBasis,
    this.eligibility,
    this.materials,
    this.englishMaterials,
    this.description,
    this.englishSummary,
    this.fullGuideHtml,
    this.notes,
    this.processingTimeLimit,
    List<String> assistingDepartments = const [],
    List<String> targetRoles = const [],
    List<String> businessCategories = const [],
    this.updatedAt,
    this.handlingStatus,
    this.onlineUrl,
    this.appId,
    this.isFavorited = false,
    this.views = 0,
    this.detailUrl,
    List<InfoServiceHallDetailStep> steps = const [],
    List<InfoServiceHallAttachment> attachments = const [],
  })  : windowBadges = List.unmodifiable(windowBadges),
        assistingDepartments = List.unmodifiable(assistingDepartments),
        targetRoles = List.unmodifiable(targetRoles),
        businessCategories = List.unmodifiable(businessCategories),
        steps = List.unmodifiable(steps),
        attachments = List.unmodifiable(attachments);

  factory InfoServiceHallDetail.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallDetail(
        id: json['sxid'] as String? ?? json['id'] as String? ?? '',
        title: json['name'] as String? ?? json['title'] as String? ?? '',
        code: json['code'] as String?,
        englishName: json['english_name'] as String?,
        departmentName:
            json['department'] as String? ?? json['department_name'] as String?,
        departmentCode: json['department_code'] as String?,
        serviceType: json['service_type'] as String?,
        handlingMode: json['handling_mode'] as String?,
        contactPhone:
            json['phone'] as String? ?? json['contact_phone'] as String?,
        contactLocation: json['window_location'] as String? ??
            json['contact_location'] as String?,
        windowBadges: _decodeList(
          json['window_badges'],
          ServiceHallWindowBadge.fromJson,
        ),
        workingHours: json['working_hours'] as String?,
        legalBasis: json['legal_basis'] as String?,
        eligibility:
            json['conditions'] as String? ?? json['eligibility'] as String?,
        materials: json['materials'] as String?,
        englishMaterials: json['english_materials'] as String?,
        description:
            json['summary'] as String? ?? json['description'] as String?,
        englishSummary: json['english_summary'] as String?,
        fullGuideHtml: json['full_guide_html'] as String?,
        notes: json['notes'] as String?,
        processingTimeLimit: json['processing_time_limit'] as String?,
        assistingDepartments: _decodeStringList(json['assisting_departments']),
        targetRoles: _decodeStringList(json['target_roles']),
        businessCategories: _decodeStringList(json['business_categories']),
        updatedAt: json['updated_at'] as String?,
        handlingStatus: _decodeEnumOrString(json['handling_status']),
        onlineUrl: json['online_url'] as String?,
        appId: json['app_id'] as String?,
        isFavorited: json['is_favorited'] as bool? ?? false,
        views: (json['views'] as num?)?.toInt() ?? 0,
        detailUrl: json['detail_url'] as String?,
        steps: _decodeList(
          json['process_steps'] ?? json['steps'],
          InfoServiceHallDetailStep.fromJson,
        ),
        attachments: _decodeList(
          json['attachments'],
          InfoServiceHallAttachment.fromJson,
        ),
      );

  final String id;
  final String title;
  final String? code;
  final String? englishName;
  final String? departmentName;
  final String? departmentCode;
  final String? serviceType;
  final String? handlingMode;
  final String? contactPhone;
  final String? contactLocation;
  final List<ServiceHallWindowBadge> windowBadges;
  final String? workingHours;
  final String? legalBasis;
  final String? eligibility;
  final String? materials;
  final String? englishMaterials;
  final String? description;
  final String? englishSummary;
  final String? fullGuideHtml;
  final String? notes;
  final String? processingTimeLimit;
  final List<String> assistingDepartments;
  final List<String> targetRoles;
  final List<String> businessCategories;
  final String? updatedAt;
  final String? handlingStatus;
  final String? onlineUrl;
  final String? appId;
  final bool isFavorited;
  final int views;
  final String? detailUrl;
  final List<InfoServiceHallDetailStep> steps;
  final List<InfoServiceHallAttachment> attachments;
}

/// One Tsinghua department/unit entry from the canonical 72-unit directory.
class DepartmentDirectoryEntry {
  const DepartmentDirectoryEntry({
    required this.code,
    required this.name,
    this.departmentCode,
    this.routeId,
    this.routeUrl,
    this.category,
    this.url,
  });

  factory DepartmentDirectoryEntry.fromJson(Map<String, dynamic> json) =>
      DepartmentDirectoryEntry(
        code: json['code'] as String? ?? '',
        name: json['name'] as String? ?? '',
        departmentCode: json['department_code'] as String?,
        routeId: json['route_id'] as String?,
        routeUrl: json['route_url'] as String?,
        category: json['category'] as String?,
        url: json['url'] as String?,
      );

  final String code;
  final String name;
  final String? departmentCode;
  final String? routeId;
  final String? routeUrl;
  final String? category;
  final String? url;
}

/// One checklist item from the read-only degree application checklist (`XWSB`).
class DegreeApplicationChecklistItem {
  const DegreeApplicationChecklistItem({
    required this.itemName,
    required this.status,
    required this.completed,
    this.detail,
  });

  factory DegreeApplicationChecklistItem.fromJson(Map<String, dynamic> json) =>
      DegreeApplicationChecklistItem(
        itemName: json['item_name'] as String? ?? '',
        status: json['status'] as String? ?? '',
        completed: json['completed'] as bool? ?? false,
        detail: json['detail'] as String?,
      );

  final String itemName;
  final String status;
  final bool completed;
  final String? detail;
}

/// Read-only degree application checklist (`学位申报检查单`).
class DegreeApplicationChecklist {
  DegreeApplicationChecklist({
    required List<Map<String, dynamic>> studentInfo,
    required List<DegreeApplicationChecklistItem> items,
    required this.completedCount,
    required this.totalCount,
  }) : studentInfo = List.unmodifiable(studentInfo),
       items = List.unmodifiable(items);

  factory DegreeApplicationChecklist.fromJson(Map<String, dynamic> json) =>
      DegreeApplicationChecklist(
        studentInfo: (json['student_info'] as List<dynamic>? ?? const [])
            .whereType<Map<String, dynamic>>()
            .toList(growable: false),
        items: _decodeList(
          json['items'],
          DegreeApplicationChecklistItem.fromJson,
        ),
        completedCount: (json['completed_count'] as num?)?.toInt() ?? 0,
        totalCount: (json['total_count'] as num?)?.toInt() ?? 0,
      );

  final List<Map<String, dynamic>> studentInfo;
  final List<DegreeApplicationChecklistItem> items;
  final int completedCount;
  final int totalCount;
}

Map<String, bool> _decodeBoolPairList(dynamic raw) {
  if (raw is! List<dynamic>) return const <String, bool>{};
  final out = <String, bool>{};
  for (final pair in raw) {
    if (pair is List<dynamic> && pair.length >= 2) {
      out[pair[0].toString()] = pair[1] == true;
    }
  }
  return out;
}

Map<String, String> _decodeStringPairList(dynamic raw) {
  if (raw is! List<dynamic>) return const <String, String>{};
  final out = <String, String>{};
  for (final pair in raw) {
    if (pair is List<dynamic> && pair.length >= 2) {
      out[pair[0].toString()] = pair[1]?.toString() ?? '';
    }
  }
  return out;
}

List<T> _decodeList<T>(
  dynamic raw,
  T Function(Map<String, dynamic>) fromJson,
) {
  if (raw is! List<dynamic>) return const [];
  return raw
      .whereType<Map<String, dynamic>>()
      .map(fromJson)
      .toList(growable: false);
}

List<String> _decodeStringList(dynamic raw) {
  if (raw is! List<dynamic>) return const <String>[];
  return raw.map((e) => e.toString()).toList(growable: false);
}

String? _decodeEnumOrString(dynamic raw) {
  if (raw == null) return null;
  if (raw is String) return raw;
  if (raw is Map<String, dynamic> && raw.isNotEmpty) {
    final first = raw.values.first;
    return first?.toString() ?? raw.keys.first;
  }
  return raw.toString();
}

// ---------------------------------------------------------------------------
// Wave 2 Full INFO Portal Models
// ---------------------------------------------------------------------------

/// University administration (`xjgfwxx`) department summary.
class XjgDepartmentSummary {
  const XjgDepartmentSummary({
    required this.dwbh,
    required this.dwmc,
    this.px,
    this.bgdd,
    this.bgdh,
    this.bgyx,
    this.bgcz,
    this.zxfs,
    this.wz,
  });

  factory XjgDepartmentSummary.fromJson(Map<String, dynamic> json) =>
      XjgDepartmentSummary(
        dwbh: json['dwbh'] as String? ?? '',
        dwmc: json['dwmc'] as String? ?? '',
        px: (json['px'] as num?)?.toInt(),
        bgdd: json['bgdd'] as String?,
        bgdh: json['bgdh'] as String?,
        bgyx: json['bgyx'] as String?,
        bgcz: json['bgcz'] as String?,
        zxfs: json['zxfs'] as String?,
        wz: json['wz'] as String?,
      );

  final String dwbh;
  final String dwmc;
  final int? px;
  final String? bgdd;
  final String? bgdh;
  final String? bgyx;
  final String? bgcz;
  final String? zxfs;
  final String? wz;
}

/// University administration department leader entry.
class XjgDepartmentLeader {
  const XjgDepartmentLeader({
    this.id,
    this.dwbh,
    required this.xm,
    this.zw,
    this.fgnr,
    this.bgdd,
    this.bgdh,
    this.yx,
    this.px,
  });

  factory XjgDepartmentLeader.fromJson(Map<String, dynamic> json) =>
      XjgDepartmentLeader(
        id: json['id'] as String?,
        dwbh: json['dwbh'] as String?,
        xm: json['xm'] as String? ?? '',
        zw: json['zw'] as String?,
        fgnr: json['fgnr'] as String?,
        bgdd: json['bgdd'] as String?,
        bgdh: json['bgdh'] as String?,
        yx: json['yx'] as String?,
        px: (json['px'] as num?)?.toInt(),
      );

  final String? id;
  final String? dwbh;
  final String xm;
  final String? zw;
  final String? fgnr;
  final String? bgdd;
  final String? bgdh;
  final String? yx;
  final int? px;
}

/// Office contact record under an `xjgfwxx` department office.
class XjgOfficeContact {
  const XjgOfficeContact({
    this.id,
    this.ksbh,
    this.dwbh,
    this.lxfs,
    this.bgdd,
    this.bgdh,
    this.bgyx,
    this.bgcz,
    this.wz,
    this.mapUrl,
  });

  factory XjgOfficeContact.fromJson(Map<String, dynamic> json) =>
      XjgOfficeContact(
        id: json['id'] as String?,
        ksbh: json['ksbh'] as String?,
        dwbh: json['dwbh'] as String?,
        lxfs: json['lxfs'] as String?,
        bgdd: json['bgdd'] as String?,
        bgdh: json['bgdh'] as String?,
        bgyx: json['bgyx'] as String?,
        bgcz: json['bgcz'] as String?,
        wz: json['wz'] as String?,
        mapUrl: json['map_url'] as String?,
      );

  final String? id;
  final String? ksbh;
  final String? dwbh;
  final String? lxfs;
  final String? bgdd;
  final String? bgdh;
  final String? bgyx;
  final String? bgcz;
  final String? wz;
  final String? mapUrl;
}

/// Sub-office entry inside an `xjgfwxx` department detail.
class XjgDepartmentOffice {
  XjgDepartmentOffice({
    this.ksbh,
    this.dwbh,
    required this.ksmc,
    this.kszz,
    this.bgdd,
    this.bgdh,
    this.bgyx,
    this.bgcz,
    this.wz,
    this.px,
    List<XjgOfficeContact> contacts = const <XjgOfficeContact>[],
  }) : contacts = List.unmodifiable(contacts);

  factory XjgDepartmentOffice.fromJson(Map<String, dynamic> json) =>
      XjgDepartmentOffice(
        ksbh: json['ksbh'] as String?,
        dwbh: json['dwbh'] as String?,
        ksmc: json['ksmc'] as String? ?? '',
        kszz: json['kszz'] as String?,
        bgdd: json['bgdd'] as String?,
        bgdh: json['bgdh'] as String?,
        bgyx: json['bgyx'] as String?,
        bgcz: json['bgcz'] as String?,
        wz: json['wz'] as String?,
        px: (json['px'] as num?)?.toInt(),
        contacts: _decodeList(json['contacts'], XjgOfficeContact.fromJson),
      );

  final String? ksbh;
  final String? dwbh;
  final String ksmc;
  final String? kszz;
  final String? bgdd;
  final String? bgdh;
  final String? bgyx;
  final String? bgcz;
  final String? wz;
  final int? px;
  final List<XjgOfficeContact> contacts;
}

/// Contact entry attached to an `xjgfwxx` service item.
class XjgServiceContact {
  const XjgServiceContact({
    this.id,
    this.sxbh,
    this.ksbh,
    this.ksmc,
    this.lxfs,
    this.bgdd,
    this.bgdh,
    this.bgyx,
    this.wz,
    this.mapUrl,
  });

  factory XjgServiceContact.fromJson(Map<String, dynamic> json) =>
      XjgServiceContact(
        id: json['id'] as String?,
        sxbh: json['sxbh'] as String?,
        ksbh: json['ksbh'] as String?,
        ksmc: json['ksmc'] as String?,
        lxfs: json['lxfs'] as String?,
        bgdd: json['bgdd'] as String?,
        bgdh: json['bgdh'] as String?,
        bgyx: json['bgyx'] as String?,
        wz: json['wz'] as String?,
        mapUrl: json['map_url'] as String?,
      );

  final String? id;
  final String? sxbh;
  final String? ksbh;
  final String? ksmc;
  final String? lxfs;
  final String? bgdd;
  final String? bgdh;
  final String? bgyx;
  final String? wz;
  final String? mapUrl;
}

/// Service item in `xjgfwxx` department guide or search results.
class XjgServiceItem {
  XjgServiceItem({
    this.sxbh,
    this.dwbh,
    this.dwmc,
    this.ksbh,
    this.ksmc,
    required this.sxmc,
    this.sxnr,
    this.blsj,
    this.bldd,
    this.bllx,
    this.fwlj,
    this.px,
    List<XjgServiceContact> contacts = const <XjgServiceContact>[],
  }) : contacts = List.unmodifiable(contacts);

  factory XjgServiceItem.fromJson(Map<String, dynamic> json) => XjgServiceItem(
        sxbh: json['sxbh'] as String?,
        dwbh: json['dwbh'] as String?,
        dwmc: json['dwmc'] as String?,
        ksbh: json['ksbh'] as String?,
        ksmc: json['ksmc'] as String?,
        sxmc: json['sxmc'] as String? ?? '',
        sxnr: json['sxnr'] as String?,
        blsj: json['blsj'] as String?,
        bldd: json['bldd'] as String?,
        bllx: json['bllx'] as String?,
        fwlj: json['fwlj'] as String?,
        px: (json['px'] as num?)?.toInt(),
        contacts: _decodeList(json['contacts'], XjgServiceContact.fromJson),
      );

  final String? sxbh;
  final String? dwbh;
  final String? dwmc;
  final String? ksbh;
  final String? ksmc;
  final String sxmc;
  final String? sxnr;
  final String? blsj;
  final String? bldd;
  final String? bllx;
  final String? fwlj;
  final int? px;
  final List<XjgServiceContact> contacts;
}

/// Detailed `xjgfwxx` department guide.
class XjgDepartmentDetail {
  XjgDepartmentDetail({
    this.department,
    List<XjgDepartmentLeader> leaders = const <XjgDepartmentLeader>[],
    List<XjgDepartmentOffice> offices = const <XjgDepartmentOffice>[],
    List<XjgServiceItem> serviceItems = const <XjgServiceItem>[],
    this.hasDirectory = false,
  })  : leaders = List.unmodifiable(leaders),
        offices = List.unmodifiable(offices),
        serviceItems = List.unmodifiable(serviceItems);

  factory XjgDepartmentDetail.fromJson(Map<String, dynamic> json) =>
      XjgDepartmentDetail(
        department: json['department'] is Map<String, dynamic>
            ? XjgDepartmentSummary.fromJson(
                json['department'] as Map<String, dynamic>,
              )
            : null,
        leaders: _decodeList(json['leaders'], XjgDepartmentLeader.fromJson),
        offices: _decodeList(json['offices'], XjgDepartmentOffice.fromJson),
        serviceItems:
            _decodeList(json['service_items'], XjgServiceItem.fromJson),
        hasDirectory: json['has_directory'] as bool? ?? false,
      );

  final XjgDepartmentSummary? department;
  final List<XjgDepartmentLeader> leaders;
  final List<XjgDepartmentOffice> offices;
  final List<XjgServiceItem> serviceItems;
  final bool hasDirectory;
}

/// Staff contact entry in an `xjgfwxx` department directory.
class XjgStaffContact {
  const XjgStaffContact({
    this.id,
    this.dwbh,
    required this.xm,
    this.zw,
    this.fgnr,
    this.bgdh,
    this.yx,
    this.px,
  });

  factory XjgStaffContact.fromJson(Map<String, dynamic> json) =>
      XjgStaffContact(
        id: json['id'] as String?,
        dwbh: json['dwbh'] as String?,
        xm: json['xm'] as String? ?? '',
        zw: json['zw'] as String?,
        fgnr: json['fgnr'] as String?,
        bgdh: json['bgdh'] as String?,
        yx: json['yx'] as String?,
        px: (json['px'] as num?)?.toInt(),
      );

  final String? id;
  final String? dwbh;
  final String xm;
  final String? zw;
  final String? fgnr;
  final String? bgdh;
  final String? yx;
  final int? px;
}

/// Staff directory for one `xjgfwxx` department.
class XjgDepartmentDirectory {
  XjgDepartmentDirectory({
    this.department,
    List<XjgStaffContact> contacts = const <XjgStaffContact>[],
  }) : contacts = List.unmodifiable(contacts);

  factory XjgDepartmentDirectory.fromJson(Map<String, dynamic> json) =>
      XjgDepartmentDirectory(
        department: json['department'] is Map<String, dynamic>
            ? XjgDepartmentSummary.fromJson(
                json['department'] as Map<String, dynamic>,
              )
            : null,
        contacts: _decodeList(json['contacts'], XjgStaffContact.fromJson),
      );

  final XjgDepartmentSummary? department;
  final List<XjgStaffContact> contacts;
}

/// Search results from `xjgfwxx` university administration service guide.
class XjgServiceSearchResult {
  XjgServiceSearchResult({
    required this.condition,
    List<XjgServiceItem> items = const <XjgServiceItem>[],
    List<XjgDepartmentSummary> departments = const <XjgDepartmentSummary>[],
    List<XjgDepartmentOffice> offices = const <XjgDepartmentOffice>[],
  })  : items = List.unmodifiable(items),
        departments = List.unmodifiable(departments),
        offices = List.unmodifiable(offices);

  factory XjgServiceSearchResult.fromJson(Map<String, dynamic> json) =>
      XjgServiceSearchResult(
        condition: json['condition'] as String? ?? '',
        items: _decodeList(json['items'], XjgServiceItem.fromJson),
        departments:
            _decodeList(json['departments'], XjgDepartmentSummary.fromJson),
        offices: _decodeList(json['offices'], XjgDepartmentOffice.fromJson),
      );

  final String condition;
  final List<XjgServiceItem> items;
  final List<XjgDepartmentSummary> departments;
  final List<XjgDepartmentOffice> offices;
}

/// Read-only INFO meeting room entry.
class InfoMeetingRoom {
  InfoMeetingRoom({
    this.roomId,
    required this.name,
    this.buildingOrLocation,
    this.department,
    this.capacity,
    List<String> equipment = const <String>[],
    this.status,
    this.contact,
    this.remark,
    this.detailUrl,
  }) : equipment = List.unmodifiable(equipment);

  factory InfoMeetingRoom.fromJson(Map<String, dynamic> json) =>
      InfoMeetingRoom(
        roomId: json['room_id'] as String?,
        name: json['name'] as String? ?? '',
        buildingOrLocation: json['building_or_location'] as String?,
        department: json['department'] as String?,
        capacity: (json['capacity'] as num?)?.toInt(),
        equipment: _decodeStringList(json['equipment']),
        status: json['status'] as String?,
        contact: json['contact'] as String?,
        remark: json['remark'] as String?,
        detailUrl: json['detail_url'] as String?,
      );

  final String? roomId;
  final String name;
  final String? buildingOrLocation;
  final String? department;
  final int? capacity;
  final List<String> equipment;
  final String? status;
  final String? contact;
  final String? remark;
  final String? detailUrl;
}

/// Paginated/listed INFO meeting rooms response.
class InfoMeetingRoomList {
  InfoMeetingRoomList({
    List<InfoMeetingRoom> rooms = const <InfoMeetingRoom>[],
    this.total,
    this.page,
    this.totalPages,
  }) : rooms = List.unmodifiable(rooms);

  factory InfoMeetingRoomList.fromJson(Map<String, dynamic> json) =>
      InfoMeetingRoomList(
        rooms: _decodeList(json['rooms'], InfoMeetingRoom.fromJson),
        total: (json['total'] as num?)?.toInt(),
        page: (json['page'] as num?)?.toInt(),
        totalPages: (json['total_pages'] as num?)?.toInt(),
      );

  final List<InfoMeetingRoom> rooms;
  final int? total;
  final int? page;
  final int? totalPages;
}

/// One course inside a graduate student's personal study plan (`个人培养计划`).
class GraduatePersonalPlanCourse {
  const GraduatePersonalPlanCourse({
    required this.courseId,
    required this.name,
    required this.credit,
    required this.courseAttribute,
    this.assessmentMethod,
    this.semester,
    this.department,
    this.status,
  });

  factory GraduatePersonalPlanCourse.fromJson(Map<String, dynamic> json) =>
      GraduatePersonalPlanCourse(
        courseId: json['course_id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        credit: (json['credit'] as num?)?.toDouble() ?? 0.0,
        courseAttribute: json['course_attribute'] as String? ?? '',
        assessmentMethod: json['assessment_method'] as String?,
        semester: json['semester'] as String?,
        department: json['department'] as String?,
        status: json['status'] as String?,
      );

  final String courseId;
  final String name;
  final double credit;
  final String courseAttribute;
  final String? assessmentMethod;
  final String? semester;
  final String? department;
  final String? status;
}

/// Graduate student's personal study plan (`个人培养计划`).
class GraduatePersonalPlan {
  GraduatePersonalPlan({
    List<GraduatePersonalPlanCourse> courses =
        const <GraduatePersonalPlanCourse>[],
    this.totalCredit = 0.0,
  }) : courses = List.unmodifiable(courses);

  factory GraduatePersonalPlan.fromJson(Map<String, dynamic> json) =>
      GraduatePersonalPlan(
        courses:
            _decodeList(json['courses'], GraduatePersonalPlanCourse.fromJson),
        totalCredit: (json['total_credit'] as num?)?.toDouble() ?? 0.0,
      );

  final List<GraduatePersonalPlanCourse> courses;
  final double totalCredit;
}

/// Holiday or schedule-adjustment notice referenced on the official INFO school calendar.
class OfficialSchoolCalendarNotice {
  const OfficialSchoolCalendarNotice({
    required this.title,
    required this.url,
    this.diagramUrl,
  });

  factory OfficialSchoolCalendarNotice.fromJson(Map<String, dynamic> json) =>
      OfficialSchoolCalendarNotice(
        title: json['title'] as String? ?? '',
        url: json['url'] as String? ?? '',
        diagramUrl: json['diagram_url'] as String?,
      );

  final String title;
  final String url;
  final String? diagramUrl;
}

/// Official INFO school calendar article & image/notice metadata.
class OfficialSchoolCalendarInfo {
  OfficialSchoolCalendarInfo({
    this.xxid,
    required this.columnId,
    required this.title,
    this.publishedAt,
    this.department,
    List<String> calendarImageUrls = const <String>[],
    this.englishCalendarUrl,
    List<OfficialSchoolCalendarNotice> holidayNotices =
        const <OfficialSchoolCalendarNotice>[],
    List<String> adjustmentDiagramUrls = const <String>[],
    this.rawHtml = '',
  })  : calendarImageUrls = List.unmodifiable(calendarImageUrls),
        holidayNotices = List.unmodifiable(holidayNotices),
        adjustmentDiagramUrls = List.unmodifiable(adjustmentDiagramUrls);

  factory OfficialSchoolCalendarInfo.fromJson(Map<String, dynamic> json) =>
      OfficialSchoolCalendarInfo(
        xxid: json['xxid'] as String?,
        columnId: json['column_id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        publishedAt: json['published_at'] as String?,
        department: json['department'] as String?,
        calendarImageUrls: _decodeStringList(json['calendar_image_urls']),
        englishCalendarUrl: json['english_calendar_url'] as String?,
        holidayNotices: _decodeList(
          json['holiday_notices'],
          OfficialSchoolCalendarNotice.fromJson,
        ),
        adjustmentDiagramUrls:
            _decodeStringList(json['adjustment_diagram_urls']),
        rawHtml: json['raw_html'] as String? ?? '',
      );

  final String? xxid;
  final String columnId;
  final String title;
  final String? publishedAt;
  final String? department;
  final List<String> calendarImageUrls;
  final String? englishCalendarUrl;
  final List<OfficialSchoolCalendarNotice> holidayNotices;
  final List<String> adjustmentDiagramUrls;
  final String rawHtml;
}

/// Attachment entry inside `PortalAppDetailInfo`.
class PortalAppAttachment {
  const PortalAppAttachment({required this.title, required this.url});

  factory PortalAppAttachment.fromJson(Map<String, dynamic> json) =>
      PortalAppAttachment(
        title: json['title'] as String? ?? '',
        url: json['url'] as String? ?? '',
      );

  final String title;
  final String url;
}

/// Detailed portal application info returned by `getYyfwInfo`.
class PortalAppDetailInfo {
  PortalAppDetailInfo({
    required this.yyfwId,
    this.name,
    this.description,
    this.departmentName,
    this.contactPhone,
    List<PortalAppAttachment> attachments = const <PortalAppAttachment>[],
  }) : attachments = List.unmodifiable(attachments);

  factory PortalAppDetailInfo.fromJson(Map<String, dynamic> json) =>
      PortalAppDetailInfo(
        yyfwId: json['yyfw_id'] as String? ?? '',
        name: json['name'] as String?,
        description: json['description'] as String?,
        departmentName: json['department_name'] as String?,
        contactPhone: json['contact_phone'] as String?,
        attachments:
            _decodeList(json['attachments'], PortalAppAttachment.fromJson),
      );

  final String yyfwId;
  final String? name;
  final String? description;
  final String? departmentName;
  final String? contactPhone;
  final List<PortalAppAttachment> attachments;
}

/// Resolved online launch / roaming information for a service hall app.
class InfoServiceHallOnlineLaunch {
  const InfoServiceHallOnlineLaunch({
    required this.appId,
    required this.isOnline,
    this.roamingUrl,
    this.nextUrl,
    this.introUrl,
    this.appDescription,
  });

  factory InfoServiceHallOnlineLaunch.fromJson(Map<String, dynamic> json) =>
      InfoServiceHallOnlineLaunch(
        appId: json['app_id'] as String? ?? '',
        isOnline: json['is_online'] as bool? ?? false,
        roamingUrl: json['roaming_url'] as String?,
        nextUrl: json['next_url'] as String?,
        introUrl: json['intro_url'] as String?,
        appDescription: json['app_description'] is Map<String, dynamic>
            ? InfoPortalAppDescription.fromJson(
                json['app_description'] as Map<String, dynamic>,
              )
            : null,
      );

  final String appId;
  final bool isOnline;
  final String? roamingUrl;
  final String? nextUrl;
  final String? introUrl;
  final InfoPortalAppDescription? appDescription;
}

/// Related application card inside an INFO news detail.
class NewsRelatedApp {
  const NewsRelatedApp({
    required this.id,
    required this.name,
    this.departmentName,
    this.iconSvg,
  });

  factory NewsRelatedApp.fromJson(Map<String, dynamic> json) => NewsRelatedApp(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        departmentName: json['department_name'] as String?,
        iconSvg: json['icon_svg'] as String?,
      );

  final String id;
  final String name;
  final String? departmentName;
  final String? iconSvg;
}

/// Related link extracted from an INFO news detail.
class NewsRelatedLink {
  const NewsRelatedLink({required this.title, required this.url});

  factory NewsRelatedLink.fromJson(Map<String, dynamic> json) =>
      NewsRelatedLink(
        title: json['title'] as String? ?? '',
        url: json['url'] as String? ?? '',
      );

  final String title;
  final String url;
}

/// Recent/related news entry inside a column or news detail.
class NewsRelatedRecentItem {
  const NewsRelatedRecentItem({
    required this.id,
    required this.title,
    this.url,
    this.publishedAt,
    this.departmentName,
    this.channelId,
  });

  factory NewsRelatedRecentItem.fromJson(Map<String, dynamic> json) =>
      NewsRelatedRecentItem(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        url: json['url'] as String?,
        publishedAt: json['published_at'] as String?,
        departmentName: json['department_name'] as String?,
        channelId: json['channel_id'] as String?,
      );

  final String id;
  final String title;
  final String? url;
  final String? publishedAt;
  final String? departmentName;
  final String? channelId;
}

/// Attachment entry inside an `InfoNewsDetail`.
class InfoNewsAttachment {
  const InfoNewsAttachment({required this.id, required this.name});

  factory InfoNewsAttachment.fromJson(Map<String, dynamic> json) =>
      InfoNewsAttachment(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
      );

  final String id;
  final String name;
}

/// Enriched INFO news article detail with bilingual content, tags, and related items.
class InfoNewsDetail {
  InfoNewsDetail({
    required this.id,
    required this.title,
    required this.contentHtml,
    required this.summary,
    List<InfoNewsAttachment> attachments = const <InfoNewsAttachment>[],
    this.subtitle,
    this.departmentName,
    this.departmentCode,
    this.publishedAt,
    this.channelId,
    this.channelName,
    this.categoryName,
    this.parentCategoryName,
    this.isFavorited = false,
    this.hasNativeEnglish = false,
    this.titleEn,
    this.contentEnHtml,
    List<String> tags = const <String>[],
    List<NewsRelatedApp> relatedApps = const <NewsRelatedApp>[],
    List<NewsRelatedLink> relatedLinks = const <NewsRelatedLink>[],
    List<NewsRelatedRecentItem> recentRelatedNews =
        const <NewsRelatedRecentItem>[],
  })  : attachments = List.unmodifiable(attachments),
        tags = List.unmodifiable(tags),
        relatedApps = List.unmodifiable(relatedApps),
        relatedLinks = List.unmodifiable(relatedLinks),
        recentRelatedNews = List.unmodifiable(recentRelatedNews);

  factory InfoNewsDetail.fromJson(Map<String, dynamic> json) => InfoNewsDetail(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        contentHtml: json['content_html'] as String? ?? '',
        summary: json['summary'] as String? ?? '',
        attachments:
            _decodeList(json['attachments'], InfoNewsAttachment.fromJson),
        subtitle: json['subtitle'] as String?,
        departmentName: json['department_name'] as String?,
        departmentCode: json['department_code'] as String?,
        publishedAt: json['published_at'] as String?,
        channelId: json['channel_id'] as String?,
        channelName: json['channel_name'] as String?,
        categoryName: json['category_name'] as String?,
        parentCategoryName: json['parent_category_name'] as String?,
        isFavorited: json['is_favorited'] as bool? ?? false,
        hasNativeEnglish: json['has_native_english'] as bool? ?? false,
        titleEn: json['title_en'] as String?,
        contentEnHtml: json['content_en_html'] as String?,
        tags: _decodeStringList(json['tags']),
        relatedApps:
            _decodeList(json['related_apps'], NewsRelatedApp.fromJson),
        relatedLinks:
            _decodeList(json['related_links'], NewsRelatedLink.fromJson),
        recentRelatedNews: _decodeList(
          json['recent_related_news'],
          NewsRelatedRecentItem.fromJson,
        ),
      );

  final String id;
  final String title;
  final String contentHtml;
  final String summary;
  final List<InfoNewsAttachment> attachments;
  final String? subtitle;
  final String? departmentName;
  final String? departmentCode;
  final String? publishedAt;
  final String? channelId;
  final String? channelName;
  final String? categoryName;
  final String? parentCategoryName;
  final bool isFavorited;
  final bool hasNativeEnglish;
  final String? titleEn;
  final String? contentEnHtml;
  final List<String> tags;
  final List<NewsRelatedApp> relatedApps;
  final List<NewsRelatedLink> relatedLinks;
  final List<NewsRelatedRecentItem> recentRelatedNews;
}

/// Student news column entry with optional recent articles.
class InfoNewsColumnItem {
  InfoNewsColumnItem({
    required this.id,
    required this.name,
    this.nameEn,
    this.sortOrder,
    List<NewsRelatedRecentItem> items = const <NewsRelatedRecentItem>[],
  }) : items = List.unmodifiable(items);

  factory InfoNewsColumnItem.fromJson(Map<String, dynamic> json) =>
      InfoNewsColumnItem(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        nameEn: json['name_en'] as String?,
        sortOrder: (json['sort_order'] as num?)?.toInt(),
        items: _decodeList(json['items'], NewsRelatedRecentItem.fromJson),
      );

  final String id;
  final String name;
  final String? nameEn;
  final int? sortOrder;
  final List<NewsRelatedRecentItem> items;
}

/// Right-rail article item in student news homepage.
class InfoNewsStudentRightItem {
  const InfoNewsStudentRightItem({
    required this.id,
    required this.title,
    this.url,
    this.publishedAt,
    this.departmentName,
    this.channelId,
    this.channelName,
  });

  factory InfoNewsStudentRightItem.fromJson(Map<String, dynamic> json) =>
      InfoNewsStudentRightItem(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        url: json['url'] as String?,
        publishedAt: json['published_at'] as String?,
        departmentName: json['department_name'] as String?,
        channelId: json['channel_id'] as String?,
        channelName: json['channel_name'] as String?,
      );

  final String id;
  final String title;
  final String? url;
  final String? publishedAt;
  final String? departmentName;
  final String? channelId;
  final String? channelName;
}

/// Department filter/subscription option for INFO news.
class InfoNewsDepartmentOption {
  const InfoNewsDepartmentOption({
    required this.id,
    required this.name,
    this.count,
  });

  factory InfoNewsDepartmentOption.fromJson(Map<String, dynamic> json) =>
      InfoNewsDepartmentOption(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        count: (json['count'] as num?)?.toInt(),
      );

  final String id;
  final String name;
  final int? count;
}

/// Today's office notice (`今日办公通知`) entry.
class InfoNewsTodayOfficeNotice {
  const InfoNewsTodayOfficeNotice({
    required this.id,
    required this.title,
    this.url,
    this.publishedAt,
    this.departmentName,
    this.channelId,
    this.isTop = false,
  });

  factory InfoNewsTodayOfficeNotice.fromJson(Map<String, dynamic> json) =>
      InfoNewsTodayOfficeNotice(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        url: json['url'] as String?,
        publishedAt: json['published_at'] as String?,
        departmentName: json['department_name'] as String?,
        channelId: json['channel_id'] as String?,
        isTop: json['is_top'] as bool? ?? false,
      );

  final String id;
  final String title;
  final String? url;
  final String? publishedAt;
  final String? departmentName;
  final String? channelId;
  final bool isTop;
}

/// Lightweight news preview entry on the INFO workbench.
class InfoWorkbenchNewsPreviewItem {
  const InfoWorkbenchNewsPreviewItem({
    this.id = '',
    this.favoriteId = '',
    required this.title,
    this.channel = '',
    this.source = '',
    this.publishedAt = '',
    this.url = '',
    this.isTop = false,
  });

  factory InfoWorkbenchNewsPreviewItem.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchNewsPreviewItem(
        id: json['id'] as String? ?? '',
        favoriteId: json['favorite_id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        channel: json['channel'] as String? ?? '',
        source: json['source'] as String? ?? '',
        publishedAt: json['published_at'] as String? ?? '',
        url: json['url'] as String? ?? '',
        isTop: json['is_top'] as bool? ?? false,
      );

  final String id;
  final String favoriteId;
  final String title;
  final String channel;
  final String source;
  final String publishedAt;
  final String url;
  final bool isTop;
}

/// Lightweight event preview entry on the INFO workbench.
class InfoWorkbenchEventPreviewItem {
  const InfoWorkbenchEventPreviewItem({
    this.id = '',
    required this.title,
    this.category = '',
    this.department = '',
    this.location = '',
    this.startTime = '',
    this.endTime = '',
    this.url = '',
  });

  factory InfoWorkbenchEventPreviewItem.fromJson(Map<String, dynamic> json) =>
      InfoWorkbenchEventPreviewItem(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        category: json['category'] as String? ?? '',
        department: json['department'] as String? ?? '',
        location: json['location'] as String? ?? '',
        startTime: json['start_time'] as String? ?? '',
        endTime: json['end_time'] as String? ?? '',
        url: json['url'] as String? ?? '',
      );

  final String id;
  final String title;
  final String category;
  final String department;
  final String location;
  final String startTime;
  final String endTime;
  final String url;
}

/// Query parameters for unified INFO search sum-size and facet endpoints.
class InfoSearchQuery {
  const InfoSearchQuery({
    required this.keyword,
    this.matchExact = false,
    this.searchType,
    this.sortByTime = true,
    this.departmentName,
    this.departmentCode,
    this.currentPage = 1,
  });

  final String keyword;
  final bool matchExact;
  /// `'title'` / `'btsearch'` for title-only search, or `'fulltext'` / `'fullsearch'` / `null`.
  final String? searchType;
  final bool sortByTime;
  final String? departmentName;
  final String? departmentCode;
  final int currentPage;
}

/// One facet bucket returned by INFO unified search facet endpoints.
class InfoSearchFacetBucket {
  const InfoSearchFacetBucket({
    this.key = '',
    required this.label,
    required this.count,
  });

  factory InfoSearchFacetBucket.fromJson(Map<String, dynamic> json) =>
      InfoSearchFacetBucket(
        key: json['key'] as String? ?? '',
        label: json['label'] as String? ?? '',
        count: (json['count'] as num?)?.toInt() ?? 0,
      );

  final String key;
  final String label;
  final int count;
}

/// Aggregate hit counts across all unified INFO search scopes.
class InfoSearchAllSumSize {
  InfoSearchAllSumSize({
    this.total = 0,
    this.news = 0,
    this.events = 0,
    this.services = 0,
    this.personal = 0,
    List<InfoSearchFacetBucket> breakdown = const <InfoSearchFacetBucket>[],
  }) : breakdown = List.unmodifiable(breakdown);

  factory InfoSearchAllSumSize.fromJson(Map<String, dynamic> json) =>
      InfoSearchAllSumSize(
        total: (json['total'] as num?)?.toInt() ?? 0,
        news: (json['news'] as num?)?.toInt() ?? 0,
        events: (json['events'] as num?)?.toInt() ?? 0,
        services: (json['services'] as num?)?.toInt() ?? 0,
        personal: (json['personal'] as num?)?.toInt() ?? 0,
        breakdown:
            _decodeList(json['breakdown'], InfoSearchFacetBucket.fromJson),
      );

  final int total;
  final int news;
  final int events;
  final int services;
  final int personal;
  final List<InfoSearchFacetBucket> breakdown;
}

/// Department sub-site column definition.
class DepartmentColumn {
  const DepartmentColumn({
    required this.lmid,
    required this.name,
    this.englishName,
    this.dwh,
    this.parentId,
    this.sortOrder,
    this.url,
  });

  factory DepartmentColumn.fromJson(Map<String, dynamic> json) =>
      DepartmentColumn(
        lmid: json['lmid'] as String? ?? '',
        name: json['name'] as String? ?? '',
        englishName: json['english_name'] as String?,
        dwh: json['dwh'] as String?,
        parentId: json['parent_id'] as String?,
        sortOrder: (json['sort_order'] as num?)?.toInt(),
        url: json['url'] as String?,
      );

  final String lmid;
  final String name;
  final String? englishName;
  final String? dwh;
  final String? parentId;
  final int? sortOrder;
  final String? url;
}

/// Department sub-site sidebar quick link (`getZyHref`).
class DepartmentSidebarLink {
  const DepartmentSidebarLink({
    required this.xxid,
    required this.title,
    this.url,
    this.urlMobile,
    this.btwjid,
  });

  factory DepartmentSidebarLink.fromJson(Map<String, dynamic> json) =>
      DepartmentSidebarLink(
        xxid: json['xxid'] as String? ?? '',
        title: json['title'] as String? ?? '',
        url: json['url'] as String?,
        urlMobile: json['url_mobile'] as String?,
        btwjid: json['btwjid'] as String?,
      );

  final String xxid;
  final String title;
  final String? url;
  final String? urlMobile;
  final String? btwjid;
}

/// Article entry inside a department sub-site column or news page.
class DepartmentColumnArticle {
  const DepartmentColumnArticle({
    required this.xxid,
    required this.title,
    this.publishTime,
    this.departmentName,
    this.lmid,
    this.lmmc,
    this.url,
    this.isTop = false,
    this.isNew = false,
    this.readCount,
  });

  factory DepartmentColumnArticle.fromJson(Map<String, dynamic> json) =>
      DepartmentColumnArticle(
        xxid: json['xxid'] as String? ?? '',
        title: json['title'] as String? ?? '',
        publishTime: json['publish_time'] as String?,
        departmentName: json['department_name'] as String?,
        lmid: json['lmid'] as String?,
        lmmc: json['lmmc'] as String?,
        url: json['url'] as String?,
        isTop: json['is_top'] as bool? ?? false,
        isNew: json['is_new'] as bool? ?? false,
        readCount: (json['read_count'] as num?)?.toInt(),
      );

  final String xxid;
  final String title;
  final String? publishTime;
  final String? departmentName;
  final String? lmid;
  final String? lmmc;
  final String? url;
  final bool isTop;
  final bool isNew;
  final int? readCount;
}

/// Parsed department sub-site template (`code`).
class DepartmentTemplate {
  DepartmentTemplate({
    required this.code,
    this.dwh,
    this.name,
    this.englishName,
    this.description,
    this.logoUrl,
    this.bannerUrl,
    List<DepartmentColumn> columns = const <DepartmentColumn>[],
    this.rotationLmid,
    List<String> sidebarButtonIds = const <String>[],
    List<String> qrCodeUrls = const <String>[],
    this.rawHtml = '',
  })  : columns = List.unmodifiable(columns),
        sidebarButtonIds = List.unmodifiable(sidebarButtonIds),
        qrCodeUrls = List.unmodifiable(qrCodeUrls);

  factory DepartmentTemplate.fromJson(Map<String, dynamic> json) =>
      DepartmentTemplate(
        code: json['code'] as String? ?? '',
        dwh: json['dwh'] as String?,
        name: json['name'] as String?,
        englishName: json['english_name'] as String?,
        description: json['description'] as String?,
        logoUrl: json['logo_url'] as String?,
        bannerUrl: json['banner_url'] as String?,
        columns: _decodeList(json['columns'], DepartmentColumn.fromJson),
        rotationLmid: json['rotation_lmid'] as String?,
        sidebarButtonIds: _decodeStringList(json['sidebar_button_ids']),
        qrCodeUrls: _decodeStringList(json['qr_code_urls']),
        rawHtml: json['raw_html'] as String? ?? '',
      );

  final String code;
  final String? dwh;
  final String? name;
  final String? englishName;
  final String? description;
  final String? logoUrl;
  final String? bannerUrl;
  final List<DepartmentColumn> columns;
  final String? rotationLmid;
  final List<String> sidebarButtonIds;
  final List<String> qrCodeUrls;
  final String rawHtml;
}

/// Resolution result for a department sub-site route ID or URL.
class DepartmentRouteResolution {
  const DepartmentRouteResolution({
    this.routeId,
    required this.targetUrl,
    this.departmentCode,
    this.isExternal = false,
    this.statusCode = 0,
  });

  factory DepartmentRouteResolution.fromJson(Map<String, dynamic> json) =>
      DepartmentRouteResolution(
        routeId: json['route_id'] as String?,
        targetUrl: json['target_url'] as String? ?? '',
        departmentCode: json['department_code'] as String?,
        isExternal: json['is_external'] as bool? ?? false,
        statusCode: (json['status_code'] as num?)?.toInt() ?? 0,
      );

  final String? routeId;
  final String targetUrl;
  final String? departmentCode;
  final bool isExternal;
  final int statusCode;
}

/// Paginated news list from a department sub-site.
class DepartmentNewsPage {
  DepartmentNewsPage({
    required this.currentPage,
    required this.pageSize,
    this.totalCount,
    this.totalPages,
    List<DepartmentColumnArticle> items = const <DepartmentColumnArticle>[],
  }) : items = List.unmodifiable(items);

  factory DepartmentNewsPage.fromJson(Map<String, dynamic> json) =>
      DepartmentNewsPage(
        currentPage: (json['current_page'] as num?)?.toInt() ?? 1,
        pageSize: (json['page_size'] as num?)?.toInt() ?? 20,
        totalCount: (json['total_count'] as num?)?.toInt(),
        totalPages: (json['total_pages'] as num?)?.toInt(),
        items: _decodeList(json['items'], DepartmentColumnArticle.fromJson),
      );

  final int currentPage;
  final int pageSize;
  final int? totalCount;
  final int? totalPages;
  final List<DepartmentColumnArticle> items;
}

/// One application item inside a department sub-site apps page.
class DepartmentAppItem {
  const DepartmentAppItem({
    required this.yyfwid,
    required this.name,
    this.description,
    this.category,
    this.departmentName,
    this.departmentCode,
    this.iconUrl,
    this.url,
    this.isFavorite = false,
  });

  factory DepartmentAppItem.fromJson(Map<String, dynamic> json) =>
      DepartmentAppItem(
        yyfwid: json['yyfwid'] as String? ?? '',
        name: json['name'] as String? ?? '',
        description: json['description'] as String?,
        category: json['category'] as String?,
        departmentName: json['department_name'] as String?,
        departmentCode: json['department_code'] as String?,
        iconUrl: json['icon_url'] as String?,
        url: json['url'] as String?,
        isFavorite: json['is_favorite'] as bool? ?? false,
      );

  final String yyfwid;
  final String name;
  final String? description;
  final String? category;
  final String? departmentName;
  final String? departmentCode;
  final String? iconUrl;
  final String? url;
  final bool isFavorite;
}

/// Paginated apps list from a department sub-site.
class DepartmentAppsPage {
  DepartmentAppsPage({
    required this.currentPage,
    this.totalCount,
    List<DepartmentAppItem> items = const <DepartmentAppItem>[],
  }) : items = List.unmodifiable(items);

  factory DepartmentAppsPage.fromJson(Map<String, dynamic> json) =>
      DepartmentAppsPage(
        currentPage: (json['current_page'] as num?)?.toInt() ?? 1,
        totalCount: (json['total_count'] as num?)?.toInt(),
        items: _decodeList(json['items'], DepartmentAppItem.fromJson),
      );

  final int currentPage;
  final int? totalCount;
  final List<DepartmentAppItem> items;
}

/// Typed overview info for an INFO department sub-site (`DepartmentInfo`).
class InfoDepartmentInfo {
  InfoDepartmentInfo({
    required this.code,
    this.dwh,
    required this.name,
    this.englishName,
    this.description,
    this.logoUrl,
    this.bannerUrl,
    this.websiteUrl,
    this.contactPhone,
    this.contactEmail,
    this.address,
    List<DepartmentColumn> columns = const <DepartmentColumn>[],
    List<DepartmentSidebarLink> sidebarLinks = const <DepartmentSidebarLink>[],
    this.rotationLmid,
    List<String> qrCodeUrls = const <String>[],
  })  : columns = List.unmodifiable(columns),
        sidebarLinks = List.unmodifiable(sidebarLinks),
        qrCodeUrls = List.unmodifiable(qrCodeUrls);

  factory InfoDepartmentInfo.fromJson(Map<String, dynamic> json) =>
      InfoDepartmentInfo(
        code: json['code'] as String? ?? '',
        dwh: json['dwh'] as String?,
        name: json['name'] as String? ?? '',
        englishName: json['english_name'] as String?,
        description: json['description'] as String?,
        logoUrl: json['logo_url'] as String?,
        bannerUrl: json['banner_url'] as String?,
        websiteUrl: json['website_url'] as String?,
        contactPhone: json['contact_phone'] as String?,
        contactEmail: json['contact_email'] as String?,
        address: json['address'] as String?,
        columns: _decodeList(json['columns'], DepartmentColumn.fromJson),
        sidebarLinks:
            _decodeList(json['sidebar_links'], DepartmentSidebarLink.fromJson),
        rotationLmid: json['rotation_lmid'] as String?,
        qrCodeUrls: _decodeStringList(json['qr_code_urls']),
      );

  final String code;
  final String? dwh;
  final String name;
  final String? englishName;
  final String? description;
  final String? logoUrl;
  final String? bannerUrl;
  final String? websiteUrl;
  final String? contactPhone;
  final String? contactEmail;
  final String? address;
  final List<DepartmentColumn> columns;
  final List<DepartmentSidebarLink> sidebarLinks;
  final String? rotationLmid;
  final List<String> qrCodeUrls;
}
