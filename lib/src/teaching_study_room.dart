part of '../thukit.dart';

/// Native client for Tsinghua Teaching Building Study Room Reservation
/// (`https://jxlytj.tsinghua.edu.cn`, `/site` protocol family).
class TeachingStudyRoomClient {
  TeachingStudyRoomClient._(this._handle);

  final native.ClientHandle _handle;

  /// Lists teaching building study room scenes / buildings (`GET /site/api/site/scene/list`).
  Future<String> scenesJson() => _sdkCall(
        () => _handle.teachingStudyRoomScenesJson(),
      );

  /// Lists selectable study rooms under [sceneUuid] (`GET /site/api/site/choose`).
  Future<String> chooseSitesJson({String sceneUuid = ''}) => _sdkCall(
        () => _handle.teachingStudyRoomChooseSitesJson(sceneUuid: sceneUuid),
      );

  /// Queries daily availability slots for [sceneUuid] on [date] (`YYYY-MM-DD`).
  Future<String> availabilityJson({
    required String sceneUuid,
    required String date,
    int pageNum = 1,
    int pageSize = 50,
  }) =>
      _sdkCall(
        () => _handle.teachingStudyRoomAvailabilityJson(
          sceneUuid: sceneUuid,
          date: date,
          pageNum: pageNum,
          pageSize: pageSize,
        ),
      );

  /// Queries active personal teaching study room reservations (`GET /site/api/reserve/reserveRecord`).
  Future<String> myReservationsJson({
    int pageNum = 1,
    int pageSize = 20,
  }) =>
      _sdkCall(
        () => _handle.teachingStudyRoomMyReservationsJson(
          pageNum: pageNum,
          pageSize: pageSize,
        ),
      );

  /// Queries historical personal teaching study room reservations (`GET /site/api/reserve/historyRecord`).
  Future<String> historyReservationsJson({
    String year = '',
    String startDate = '',
    String endDate = '',
    int pageNum = 1,
    int pageSize = 20,
  }) =>
      _sdkCall(
        () => _handle.teachingStudyRoomHistoryReservationsJson(
          year: year,
          startDate: startDate,
          endDate: endDate,
          pageNum: pageNum,
          pageSize: pageSize,
        ),
      );

  /// Submits a teaching study room reservation (`POST /site/api/reserve/addReserve`).
  Future<String> addReserveJson({
    required String sceneUuid,
    required String siteUuid,
    required String reserveDate,
    required String startTime,
    required String endTime,
    String title = '',
    List<String> memberIds = const <String>[],
    String? remark,
  }) =>
      _sdkCall(
        () => _handle.teachingStudyRoomAddReserveJson(
          sceneUuid: sceneUuid,
          siteUuid: siteUuid,
          reserveDate: reserveDate,
          startTime: startTime,
          endTime: endTime,
          title: title,
          memberIds: memberIds,
          remark: remark,
        ),
      );

  /// Cancels a teaching study room reservation (`POST /site/api/reserve/cancelReserve`).
  Future<String> cancelReserveJson({
    required String reserveUuid,
    String? reason,
  }) =>
      _sdkCall(
        () => _handle.teachingStudyRoomCancelReserveJson(
          reserveUuid: reserveUuid,
          reason: reason,
        ),
      );
}
