part of '../thukit.dart';

// ---------------------------------------------------------------------------
// 1. 93001 Campus Phonebook DTOs
// ---------------------------------------------------------------------------

String? _parsePhonebookCompanyType(Object? raw) {
  if (raw == null) return null;
  if (raw is String) return raw;
  if (raw is Map && raw['other'] != null) {
    return raw['other'].toString();
  }
  return raw.toString();
}

class PhonebookTopUnit {
  const PhonebookTopUnit({
    required this.name,
    required this.companyType,
    required this.companyTypeCode,
  });

  factory PhonebookTopUnit.fromJson(Map<String, dynamic> json) =>
      PhonebookTopUnit(
        name: json['name'] as String? ?? '',
        companyType: _parsePhonebookCompanyType(json['company_type']) ?? '',
        companyTypeCode: json['company_type_code'] as String? ?? '',
      );

  final String name;
  final String companyType;
  final String companyTypeCode;
}

class PhonebookSubUnit {
  const PhonebookSubUnit({
    required this.name,
    this.parentUnit,
  });

  factory PhonebookSubUnit.fromJson(Map<String, dynamic> json) =>
      PhonebookSubUnit(
        name: json['name'] as String? ?? '',
        parentUnit: json['parent_unit'] as String?,
      );

  final String name;
  final String? parentUnit;
}

class PhonebookEntry {
  const PhonebookEntry({
    this.oneCompanyName,
    this.twoCompanyName,
    this.companyAlias,
    this.phone1,
    this.phone2,
    this.location,
    this.address,
    this.handlingMatters,
    this.companyType,
  });

  factory PhonebookEntry.fromJson(Map<String, dynamic> json) => PhonebookEntry(
        oneCompanyName: json['one_company_name'] as String?,
        twoCompanyName: json['two_company_name'] as String?,
        companyAlias: json['company_alias'] as String?,
        phone1: json['phone1'] as String?,
        phone2: json['phone2'] as String?,
        location: json['location'] as String?,
        address: json['address'] as String?,
        handlingMatters: json['handling_matters'] as String?,
        companyType: _parsePhonebookCompanyType(json['company_type']),
      );

  final String? oneCompanyName;
  final String? twoCompanyName;
  final String? companyAlias;
  final String? phone1;
  final String? phone2;
  final String? location;
  final String? address;
  final String? handlingMatters;
  final String? companyType;
}

// ---------------------------------------------------------------------------
// 2. Hospital Medicine DTOs
// ---------------------------------------------------------------------------

enum HospitalMedicineCategory {
  westernMedicine('western_medicine'),
  chinesePatentMedicine('chinese_patent_medicine'),
  chineseHerbalMedicine('chinese_herbal_medicine');

  const HospitalMedicineCategory(this.wireValue);
  final String wireValue;
}

class HospitalMedicineItem {
  const HospitalMedicineItem({
    required this.sflbid,
    required this.sflbmc,
    required this.xmid,
    required this.xmmc,
    this.gg,
    this.cd,
    this.dw,
    this.dj,
  });

  factory HospitalMedicineItem.fromJson(Map<String, dynamic> json) =>
      HospitalMedicineItem(
        sflbid: json['sflbid'] as String? ?? '',
        sflbmc: json['sflbmc'] as String? ?? '',
        xmid: json['xmid'] as String? ?? '',
        xmmc: json['xmmc'] as String? ?? '',
        gg: json['gg'] as String?,
        cd: json['cd'] as String?,
        dw: json['dw'] as String?,
        dj: json['dj'] as String?,
      );

  final String sflbid;
  final String sflbmc;
  final String xmid;
  final String xmmc;
  final String? gg;
  final String? cd;
  final String? dw;
  final String? dj;
}

// ---------------------------------------------------------------------------
// 3. Ecollection DTOs
// ---------------------------------------------------------------------------

class EcollectionJournalItem {
  const EcollectionJournalItem({
    required this.id,
    required this.title,
    this.issn,
    this.eissn,
    this.publisher,
    this.subject,
    this.language,
    this.url,
    this.coverage,
    this.openAccess,
  });

  factory EcollectionJournalItem.fromJson(Map<String, dynamic> json) =>
      EcollectionJournalItem(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        issn: json['issn'] as String?,
        eissn: json['eissn'] as String?,
        publisher: json['publisher'] as String?,
        subject: json['subject'] as String?,
        language: json['language'] as String?,
        url: json['url'] as String?,
        coverage: json['coverage'] as String?,
        openAccess: json['open_access'] as bool?,
      );

  final String id;
  final String title;
  final String? issn;
  final String? eissn;
  final String? publisher;
  final String? subject;
  final String? language;
  final String? url;
  final String? coverage;
  final bool? openAccess;
}

class EcollectionJournalPage {
  const EcollectionJournalPage({
    required this.pageNum,
    required this.pageSize,
    required this.total,
    required this.items,
  });

  factory EcollectionJournalPage.fromJson(Map<String, dynamic> json) =>
      EcollectionJournalPage(
        pageNum: (json['page_num'] as num?)?.toInt() ?? 1,
        pageSize: (json['page_size'] as num?)?.toInt() ?? 20,
        total: (json['total'] as num?)?.toInt() ?? 0,
        items: _decodeList(json['items'], EcollectionJournalItem.fromJson),
      );

  final int pageNum;
  final int pageSize;
  final int total;
  final List<EcollectionJournalItem> items;
}

class EcollectionSubject {
  const EcollectionSubject({
    required this.id,
    required this.name,
    this.nameEn,
    this.parentId,
    this.count,
  });

  factory EcollectionSubject.fromJson(Map<String, dynamic> json) =>
      EcollectionSubject(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        nameEn: json['name_en'] as String?,
        parentId: json['parent_id'] as String?,
        count: (json['count'] as num?)?.toInt(),
      );

  final String id;
  final String name;
  final String? nameEn;
  final String? parentId;
  final int? count;
}

class EcollectionTopbarItem {
  const EcollectionTopbarItem({
    required this.id,
    required this.title,
    this.url,
    this.sortOrder,
  });

  factory EcollectionTopbarItem.fromJson(Map<String, dynamic> json) =>
      EcollectionTopbarItem(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        url: json['url'] as String?,
        sortOrder: (json['sort_order'] as num?)?.toInt(),
      );

  final String id;
  final String title;
  final String? url;
  final int? sortOrder;
}

class EcollectionDatabaseSummary {
  const EcollectionDatabaseSummary({
    required this.mmsid,
    this.id,
    required this.title,
    this.titleEn,
    this.databaseType,
    this.subject,
    this.language,
    this.accessUrl,
    this.brief,
    this.letter,
  });

  factory EcollectionDatabaseSummary.fromJson(Map<String, dynamic> json) =>
      EcollectionDatabaseSummary(
        mmsid: json['mmsid'] as String? ?? '',
        id: json['id'] as String?,
        title: json['title'] as String? ?? '',
        titleEn: json['title_en'] as String?,
        databaseType: json['database_type'] as String?,
        subject: json['subject'] as String?,
        language: json['language'] as String?,
        accessUrl: json['access_url'] as String?,
        brief: json['brief'] as String?,
        letter: json['letter'] as String?,
      );

  final String mmsid;
  final String? id;
  final String title;
  final String? titleEn;
  final String? databaseType;
  final String? subject;
  final String? language;
  final String? accessUrl;
  final String? brief;
  final String? letter;
}

class EcollectionDatabasePage {
  const EcollectionDatabasePage({
    required this.pageNum,
    required this.pageSize,
    required this.total,
    required this.items,
  });

  factory EcollectionDatabasePage.fromJson(Map<String, dynamic> json) =>
      EcollectionDatabasePage(
        pageNum: (json['page_num'] as num?)?.toInt() ?? 1,
        pageSize: (json['page_size'] as num?)?.toInt() ?? 20,
        total: (json['total'] as num?)?.toInt() ?? 0,
        items: _decodeList(json['items'], EcollectionDatabaseSummary.fromJson),
      );

  final int pageNum;
  final int pageSize;
  final int total;
  final List<EcollectionDatabaseSummary> items;
}

class EcollectionDatabaseDetail {
  const EcollectionDatabaseDetail({
    required this.mmsid,
    required this.title,
    this.titleEn,
    this.description,
    this.accessUrl,
    this.offCampusUrl,
    this.databaseType,
    required this.subjects,
    this.coverage,
    this.language,
    this.provider,
    this.usageGuide,
  });

  factory EcollectionDatabaseDetail.fromJson(Map<String, dynamic> json) =>
      EcollectionDatabaseDetail(
        mmsid: json['mmsid'] as String? ?? '',
        title: json['title'] as String? ?? '',
        titleEn: json['title_en'] as String?,
        description: json['description'] as String?,
        accessUrl: json['access_url'] as String?,
        offCampusUrl: json['off_campus_url'] as String?,
        databaseType: json['database_type'] as String?,
        subjects: _decodeStringList(json['subjects']),
        coverage: json['coverage'] as String?,
        language: json['language'] as String?,
        provider: json['provider'] as String?,
        usageGuide: json['usage_guide'] as String?,
      );

  final String mmsid;
  final String title;
  final String? titleEn;
  final String? description;
  final String? accessUrl;
  final String? offCampusUrl;
  final String? databaseType;
  final List<String> subjects;
  final String? coverage;
  final String? language;
  final String? provider;
  final String? usageGuide;
}

class EcollectionDatabaseType {
  const EcollectionDatabaseType({
    required this.id,
    required this.name,
    this.nameEn,
    this.count,
  });

  factory EcollectionDatabaseType.fromJson(Map<String, dynamic> json) =>
      EcollectionDatabaseType(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        nameEn: json['name_en'] as String?,
        count: (json['count'] as num?)?.toInt(),
      );

  final String id;
  final String name;
  final String? nameEn;
  final int? count;
}

class EcollectionToolItem {
  const EcollectionToolItem({
    required this.id,
    required this.name,
    this.url,
    this.description,
  });

  factory EcollectionToolItem.fromJson(Map<String, dynamic> json) =>
      EcollectionToolItem(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        url: json['url'] as String?,
        description: json['description'] as String?,
      );

  final String id;
  final String name;
  final String? url;
  final String? description;
}

class EcollectionDatabaseCount {
  const EcollectionDatabaseCount({
    required this.mmsid,
    required this.viewCount,
    this.clickCount,
  });

  factory EcollectionDatabaseCount.fromJson(Map<String, dynamic> json) =>
      EcollectionDatabaseCount(
        mmsid: json['mmsid'] as String? ?? '',
        viewCount: (json['view_count'] as num?)?.toInt() ?? 0,
        clickCount: (json['click_count'] as num?)?.toInt(),
      );

  final String mmsid;
  final int viewCount;
  final int? clickCount;
}

// ---------------------------------------------------------------------------
// 4. 93001 Logistics DTOs
// ---------------------------------------------------------------------------

class LogisticsPortalLink {
  const LogisticsPortalLink({
    required this.key,
    this.title,
    required this.url,
  });

  factory LogisticsPortalLink.fromJson(Map<String, dynamic> json) =>
      LogisticsPortalLink(
        key: json['key'] as String? ?? '',
        title: json['title'] as String?,
        url: json['url'] as String? ?? '',
      );

  final String key;
  final String? title;
  final String url;
}

class LogisticsNotice {
  const LogisticsNotice({
    required this.id,
    required this.title,
    this.content,
    this.noticeType,
    this.publishTime,
  });

  factory LogisticsNotice.fromJson(Map<String, dynamic> json) =>
      LogisticsNotice(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        content: json['content'] as String?,
        noticeType: json['notice_type'] as String?,
        publishTime: json['publish_time'] as String?,
      );

  final String id;
  final String title;
  final String? content;
  final String? noticeType;
  final String? publishTime;
}

class LogisticsAuthSession {
  const LogisticsAuthSession({
    required this.token,
    this.phone,
    this.userName,
  });

  factory LogisticsAuthSession.fromJson(Map<String, dynamic> json) =>
      LogisticsAuthSession(
        token: json['token'] as String? ?? '',
        phone: json['phone'] as String?,
        userName: json['user_name'] as String?,
      );

  final String token;
  final String? phone;
  final String? userName;
}

class LogisticsRepairOrder {
  const LogisticsRepairOrder({
    required this.id,
    this.orderNo,
    this.title,
    this.category,
    this.location,
    this.status,
    this.createdAt,
    this.updatedAt,
  });

  factory LogisticsRepairOrder.fromJson(Map<String, dynamic> json) =>
      LogisticsRepairOrder(
        id: json['id'] as String? ?? '',
        orderNo: json['order_no'] as String?,
        title: json['title'] as String?,
        category: json['category'] as String?,
        location: json['location'] as String?,
        status: json['status'] as String?,
        createdAt: json['created_at'] as String?,
        updatedAt: json['updated_at'] as String?,
      );

  final String id;
  final String? orderNo;
  final String? title;
  final String? category;
  final String? location;
  final String? status;
  final String? createdAt;
  final String? updatedAt;
}

class LogisticsRepairPage {
  const LogisticsRepairPage({
    required this.total,
    required this.items,
  });

  factory LogisticsRepairPage.fromJson(Map<String, dynamic> json) =>
      LogisticsRepairPage(
        total: (json['total'] as num?)?.toInt() ?? 0,
        items: _decodeList(json['items'], LogisticsRepairOrder.fromJson),
      );

  final int total;
  final List<LogisticsRepairOrder> items;
}

class LogisticsRepairDetail {
  const LogisticsRepairDetail({
    required this.id,
    this.orderNo,
    this.title,
    this.description,
    this.category,
    this.location,
    this.status,
    this.contactPhone,
    this.assignee,
    this.createdAt,
    this.completedAt,
    this.remark,
  });

  factory LogisticsRepairDetail.fromJson(Map<String, dynamic> json) =>
      LogisticsRepairDetail(
        id: json['id'] as String? ?? '',
        orderNo: json['order_no'] as String?,
        title: json['title'] as String?,
        description: json['description'] as String?,
        category: json['category'] as String?,
        location: json['location'] as String?,
        status: json['status'] as String?,
        contactPhone: json['contact_phone'] as String?,
        assignee: json['assignee'] as String?,
        createdAt: json['created_at'] as String?,
        completedAt: json['completed_at'] as String?,
        remark: json['remark'] as String?,
      );

  final String id;
  final String? orderNo;
  final String? title;
  final String? description;
  final String? category;
  final String? location;
  final String? status;
  final String? contactPhone;
  final String? assignee;
  final String? createdAt;
  final String? completedAt;
  final String? remark;
}

class LogisticsRestaurant {
  const LogisticsRestaurant({
    required this.id,
    required this.name,
    this.location,
    this.phone,
    this.openHours,
    this.status,
    this.imageUrl,
  });

  factory LogisticsRestaurant.fromJson(Map<String, dynamic> json) =>
      LogisticsRestaurant(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        location: json['location'] as String?,
        phone: json['phone'] as String?,
        openHours: json['open_hours'] as String?,
        status: json['status'] as String?,
        imageUrl: json['image_url'] as String?,
      );

  final String id;
  final String name;
  final String? location;
  final String? phone;
  final String? openHours;
  final String? status;
  final String? imageUrl;
}

class LogisticsDiningRule {
  const LogisticsDiningRule({
    required this.id,
    required this.title,
    this.content,
    this.mealType,
  });

  factory LogisticsDiningRule.fromJson(Map<String, dynamic> json) =>
      LogisticsDiningRule(
        id: json['id'] as String? ?? '',
        title: json['title'] as String? ?? '',
        content: json['content'] as String?,
        mealType: json['meal_type'] as String?,
      );

  final String id;
  final String title;
  final String? content;
  final String? mealType;
}

class LogisticsDiningOrderCount {
  const LogisticsDiningOrderCount({
    required this.total,
    this.active,
    this.completed,
  });

  factory LogisticsDiningOrderCount.fromJson(Map<String, dynamic> json) =>
      LogisticsDiningOrderCount(
        total: (json['total'] as num?)?.toInt() ?? 0,
        active: (json['active'] as num?)?.toInt(),
        completed: (json['completed'] as num?)?.toInt(),
      );

  final int total;
  final int? active;
  final int? completed;
}

class LogisticsDiningOrder {
  const LogisticsDiningOrder({
    required this.id,
    this.orderNo,
    this.restaurantName,
    this.mealDate,
    this.mealPeriod,
    this.guestCount,
    this.status,
    this.createdAt,
  });

  factory LogisticsDiningOrder.fromJson(Map<String, dynamic> json) =>
      LogisticsDiningOrder(
        id: json['id'] as String? ?? '',
        orderNo: json['order_no'] as String?,
        restaurantName: json['restaurant_name'] as String?,
        mealDate: json['meal_date'] as String?,
        mealPeriod: json['meal_period'] as String?,
        guestCount: (json['guest_count'] as num?)?.toInt(),
        status: json['status'] as String?,
        createdAt: json['created_at'] as String?,
      );

  final String id;
  final String? orderNo;
  final String? restaurantName;
  final String? mealDate;
  final String? mealPeriod;
  final int? guestCount;
  final String? status;
  final String? createdAt;
}

class LogisticsHotelInfo {
  const LogisticsHotelInfo({
    required this.id,
    required this.name,
    this.address,
    this.phone,
    this.description,
    this.minPrice,
    this.imageUrl,
  });

  factory LogisticsHotelInfo.fromJson(Map<String, dynamic> json) =>
      LogisticsHotelInfo(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? '',
        address: json['address'] as String?,
        phone: json['phone'] as String?,
        description: json['description'] as String?,
        minPrice: json['min_price'] as String?,
        imageUrl: json['image_url'] as String?,
      );

  final String id;
  final String name;
  final String? address;
  final String? phone;
  final String? description;
  final String? minPrice;
  final String? imageUrl;
}

class LogisticsHotelOrder {
  const LogisticsHotelOrder({
    required this.id,
    this.orderNo,
    this.hotelName,
    this.roomType,
    this.checkInDate,
    this.checkOutDate,
    this.totalPrice,
    this.status,
    this.createdAt,
  });

  factory LogisticsHotelOrder.fromJson(Map<String, dynamic> json) =>
      LogisticsHotelOrder(
        id: json['id'] as String? ?? '',
        orderNo: json['order_no'] as String?,
        hotelName: json['hotel_name'] as String?,
        roomType: json['room_type'] as String?,
        checkInDate: json['check_in_date'] as String?,
        checkOutDate: json['check_out_date'] as String?,
        totalPrice: json['total_price'] as String?,
        status: json['status'] as String?,
        createdAt: json['created_at'] as String?,
      );

  final String id;
  final String? orderNo;
  final String? hotelName;
  final String? roomType;
  final String? checkInDate;
  final String? checkOutDate;
  final String? totalPrice;
  final String? status;
  final String? createdAt;
}

// ---------------------------------------------------------------------------
// 5. PublicCampusClient Facade
// ---------------------------------------------------------------------------

/// Public campus & 93001 logistics client backed by the Rust SDK.
class PublicCampusClient {
  PublicCampusClient._(this._handle);

  final native.ClientHandle _handle;

  // -- Phonebook --

  Future<List<PhonebookTopUnit>> phonebookTopUnits() async {
    final raw = await _sdkCall(() => _handle.phonebookTopUnitsJson());
    return _decodeList(jsonDecode(raw), PhonebookTopUnit.fromJson);
  }

  Future<List<PhonebookSubUnit>> phonebookSubUnits(
    String oneCompanyName,
  ) async {
    final raw = await _sdkCall(
      () => _handle.phonebookSubUnitsJson(oneCompanyName: oneCompanyName),
    );
    return _decodeList(jsonDecode(raw), PhonebookSubUnit.fromJson);
  }

  Future<List<PhonebookEntry>> phonebookSearchByAlias(
    String query, {
    String? campusCard,
  }) async {
    final raw = await _sdkCall(
      () => _handle.phonebookSearchByAliasJson(
        query: query,
        campusCard: campusCard,
      ),
    );
    return _decodeList(jsonDecode(raw), PhonebookEntry.fromJson);
  }

  Future<List<PhonebookEntry>> phonebookListByUnit(
    String oneCompanyName, {
    String? twoCompanyName,
    String? campusCard,
  }) async {
    final raw = await _sdkCall(
      () => _handle.phonebookListByUnitJson(
        oneCompanyName: oneCompanyName,
        twoCompanyName: twoCompanyName,
        campusCard: campusCard,
      ),
    );
    return _decodeList(jsonDecode(raw), PhonebookEntry.fromJson);
  }

  // -- Hospital Medicine --

  Future<List<HospitalMedicineItem>> hospitalSearchMedicines({
    required String query,
    required HospitalMedicineCategory category,
    int page = 1,
  }) async {
    final raw = await _sdkCall(
      () => _handle.hospitalSearchMedicinesJson(
        query: query,
        category: category.wireValue,
        page: page,
      ),
    );
    return _decodeList(jsonDecode(raw), HospitalMedicineItem.fromJson);
  }

  // -- Ecollection --

  Future<EcollectionJournalPage> ecollectionListJournals({
    String? keyword,
    String? subjectId,
    String? letter,
    int pageNum = 1,
    int pageSize = 20,
  }) async {
    final raw = await _sdkCall(
      () => _handle.ecollectionListJournalsJson(
        keyword: keyword,
        subjectId: subjectId,
        letter: letter,
        pageNum: pageNum,
        pageSize: pageSize,
      ),
    );
    return EcollectionJournalPage.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  Future<List<EcollectionSubject>> ecollectionJournalSubjects() async {
    final raw = await _sdkCall(() => _handle.ecollectionJournalSubjectsJson());
    return _decodeList(jsonDecode(raw), EcollectionSubject.fromJson);
  }

  Future<List<EcollectionTopbarItem>> ecollectionJournalTopbar() async {
    final raw = await _sdkCall(() => _handle.ecollectionJournalTopbarJson());
    return _decodeList(jsonDecode(raw), EcollectionTopbarItem.fromJson);
  }

  Future<EcollectionDatabasePage> ecollectionSelectDatabasesByLetter({
    String? letter,
    String? keyword,
    String? subjectId,
    String? databaseTypeId,
    int pageNum = 1,
    int pageSize = 20,
  }) async {
    final raw = await _sdkCall(
      () => _handle.ecollectionSelectDatabasesByLetterJson(
        letter: letter,
        keyword: keyword,
        subjectId: subjectId,
        databaseTypeId: databaseTypeId,
        pageNum: pageNum,
        pageSize: pageSize,
      ),
    );
    return EcollectionDatabasePage.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  Future<EcollectionDatabaseDetail> ecollectionViewDatabaseDesc(
    String mmsid,
  ) async {
    final raw = await _sdkCall(
      () => _handle.ecollectionViewDatabaseDescJson(mmsid: mmsid),
    );
    return EcollectionDatabaseDetail.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  Future<List<EcollectionDatabaseType>> ecollectionDatabaseTypes() async {
    final raw = await _sdkCall(() => _handle.ecollectionDatabaseTypesJson());
    return _decodeList(jsonDecode(raw), EcollectionDatabaseType.fromJson);
  }

  Future<List<EcollectionSubject>> ecollectionDatabaseSubjects() async {
    final raw = await _sdkCall(() => _handle.ecollectionDatabaseSubjectsJson());
    return _decodeList(jsonDecode(raw), EcollectionSubject.fromJson);
  }

  Future<List<EcollectionToolItem>> ecollectionDatabaseTools() async {
    final raw = await _sdkCall(() => _handle.ecollectionDatabaseToolsJson());
    return _decodeList(jsonDecode(raw), EcollectionToolItem.fromJson);
  }

  Future<EcollectionDatabaseCount> ecollectionDatabaseCount(
    String mmsid,
  ) async {
    final raw = await _sdkCall(
      () => _handle.ecollectionDatabaseCountJson(mmsid: mmsid),
    );
    return EcollectionDatabaseCount.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  // -- 93001 Logistics --

  Future<List<LogisticsPortalLink>> logisticsPortalUrls() async {
    final raw = await _sdkCall(() => _handle.logisticsPortalUrlsJson());
    return _decodeList(jsonDecode(raw), LogisticsPortalLink.fromJson);
  }

  Future<List<LogisticsNotice>> logisticsPortalNotices() async {
    final raw = await _sdkCall(() => _handle.logisticsPortalNoticesJson());
    return _decodeList(jsonDecode(raw), LogisticsNotice.fromJson);
  }

  Future<LogisticsAuthSession> logisticsLogin({
    required String phone,
    required String password,
  }) async {
    final raw = await _sdkCall(
      () => _handle.logisticsLoginJson(phone: phone, password: password),
    );
    return LogisticsAuthSession.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  Future<LogisticsRepairPage> logisticsListRepairs(
    String token, {
    int? pageNum,
    int? pageSize,
  }) async {
    final raw = await _sdkCall(
      () => _handle.logisticsListRepairsJson(
        token: token,
        pageNum: pageNum,
        pageSize: pageSize,
      ),
    );
    return LogisticsRepairPage.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  Future<List<LogisticsRepairOrder>> logisticsListRepairOrders(
    String token,
  ) async {
    final raw = await _sdkCall(
      () => _handle.logisticsListRepairOrdersJson(token: token),
    );
    return _decodeList(jsonDecode(raw), LogisticsRepairOrder.fromJson);
  }

  Future<LogisticsRepairDetail> logisticsRepairDetail(
    String token,
    String repairId,
  ) async {
    final raw = await _sdkCall(
      () => _handle.logisticsRepairDetailJson(
        token: token,
        repairId: repairId,
      ),
    );
    return LogisticsRepairDetail.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  Future<List<LogisticsRestaurant>> logisticsListRestaurants(
    String token,
  ) async {
    final raw = await _sdkCall(
      () => _handle.logisticsListRestaurantsJson(token: token),
    );
    return _decodeList(jsonDecode(raw), LogisticsRestaurant.fromJson);
  }

  Future<List<LogisticsDiningRule>> logisticsDiningRules(String token) async {
    final raw = await _sdkCall(
      () => _handle.logisticsDiningRulesJson(token: token),
    );
    return _decodeList(jsonDecode(raw), LogisticsDiningRule.fromJson);
  }

  Future<LogisticsDiningOrderCount> logisticsDiningOrderNum(
    String token,
  ) async {
    final raw = await _sdkCall(
      () => _handle.logisticsDiningOrderNumJson(token: token),
    );
    return LogisticsDiningOrderCount.fromJson(
      jsonDecode(raw) as Map<String, dynamic>,
    );
  }

  Future<List<LogisticsDiningOrder>> logisticsListDiningOrders(
    String token,
  ) async {
    final raw = await _sdkCall(
      () => _handle.logisticsListDiningOrdersJson(token: token),
    );
    return _decodeList(jsonDecode(raw), LogisticsDiningOrder.fromJson);
  }

  Future<List<LogisticsHotelInfo>> logisticsListHotels(String token) async {
    final raw = await _sdkCall(
      () => _handle.logisticsListHotelsJson(token: token),
    );
    return _decodeList(jsonDecode(raw), LogisticsHotelInfo.fromJson);
  }

  Future<List<LogisticsHotelOrder>> logisticsListHotelOrders(
    String token,
  ) async {
    final raw = await _sdkCall(
      () => _handle.logisticsListHotelOrdersJson(token: token),
    );
    return _decodeList(jsonDecode(raw), LogisticsHotelOrder.fromJson);
  }
}
