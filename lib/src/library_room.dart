part of '../thukit.dart';

/// One reservable study room in the library's study-room application
/// (`研读间`).
class LibraryRoom {
  const LibraryRoom({
    required this.deviceId,
    required this.name,
    required this.minReserveMinutes,
  });

  /// The service's own room identifier.
  ///
  /// It is printed on the room's page, so it is not a secret; it is carried as
  /// a plain number because it is the only handle a caller has for a room.
  final BigInt deviceId;

  /// The room name the service prints.
  final String name;

  /// The shortest reservation the service accepts for this room, in minutes.
  final BigInt minReserveMinutes;
}

/// One group of reservable rooms the service files under a shared kind.
class LibraryRoomKind {
  LibraryRoomKind({
    required this.kindId,
    required this.kindName,
    required List<LibraryRoom> rooms,
  }) : rooms = List.unmodifiable(rooms);

  final BigInt kindId;
  final String kindName;
  final List<LibraryRoom> rooms;
}

/// The reservable study-room catalogue.
class LibraryRoomCatalog {
  LibraryRoomCatalog({
    required List<LibraryRoomKind> kinds,
    required this.roomCount,
  }) : kinds = List.unmodifiable(kinds);

  final List<LibraryRoomKind> kinds;

  /// The number of reservable rooms across every kind.
  final int roomCount;

  bool get isEmpty => roomCount == 0;
}

/// One participant of a reservation, by printed name only.
///
/// The service also sends each participant's campus account name. It is
/// deliberately not exposed here.
class LibraryRoomMember {
  const LibraryRoomMember({required this.name});

  final String name;
}

/// One reservation held by this account.
///
/// [date], [beginTime] and [endTime] are carried exactly as the service wrote
/// them. The service supplies no zone, so none is converted here.
///
/// The service's own cancellation handle is deliberately not exposed: no
/// cancellation is reachable through this client.
/// Signed-in CAB study-room account profile returned by `GET /ic-web/auth/userInfo`.
class LibraryRoomAccountInfo {
  const LibraryRoomAccountInfo({
    required this.accNo,
    this.email,
    this.phone,
    required this.hasEmail,
    required this.hasPhone,
  });

  final BigInt accNo;
  final String? email;
  final String? phone;
  final bool hasEmail;
  final bool hasPhone;
}

/// One occupied reservation slot returned by `GET /ic-web/reserve`.
class LibraryRoomSlot {
  const LibraryRoomSlot({
    required this.beginTime,
    required this.endTime,
    this.status,
    this.title,
  });

  final String beginTime;
  final String endTime;
  final int? status;
  final String? title;
}

/// Real-time availability and reservation rules for one room on a given date.
class LibraryRoomAvailability {
  LibraryRoomAvailability({
    required this.deviceId,
    required this.deviceName,
    this.kindId,
    this.kindName,
    this.minUsers,
    this.maxUsers,
    this.openStart,
    this.openEnd,
    this.minReserveMinutes,
    this.maxReserveMinutes,
    required List<LibraryRoomSlot> reservations,
  }) : reservations = List.unmodifiable(reservations);

  final BigInt deviceId;
  final String deviceName;
  final BigInt? kindId;
  final String? kindName;
  final int? minUsers;
  final int? maxUsers;
  final String? openStart;
  final String? openEnd;
  final BigInt? minReserveMinutes;
  final BigInt? maxReserveMinutes;
  final List<LibraryRoomSlot> reservations;
}

/// One member candidate returned by `GET /ic-web/account/getMembers`.
class LibraryRoomMemberCandidate {
  const LibraryRoomMemberCandidate({
    required this.accNo,
    required this.name,
    required this.disabled,
  });

  final BigInt accNo;
  final String name;
  final bool disabled;
}

class LibraryRoomRecord {
  LibraryRoomRecord({
    required this.name,
    required this.deviceName,
    required this.kindName,
    required this.date,
    required this.beginTime,
    required this.endTime,
    required List<LibraryRoomMember> members,
    this.uuid,
    this.resvId,
    this.status,
  }) : members = List.unmodifiable(members);

  /// The name the reservation is held under.
  final String name;

  final String deviceName;
  final String kindName;
  final String date;
  final String beginTime;
  final String endTime;
  final List<LibraryRoomMember> members;
  final String? uuid;
  final BigInt? resvId;
  final int? status;
}

/// The library's study-room application (`研读间`).
///
/// Both reads are live and account-bound to the INFO/WebVPN session this client
/// already holds, and neither is served from cache: a room can be withdrawn or
/// reopened between requests, so a retained catalogue would present an unusable
/// room as reservable.
///
/// This API is read-only by construction. The application's own campus login is
/// deliberately not implemented — the reference derives the application id it
/// would submit from a response, and this client performs no second campus login
/// — so an expired session is reported as an authentication failure rather than
/// answered with an empty catalogue.
class LibraryRoomClient {
  LibraryRoomClient._(this._handle);

  final native.ClientHandle _handle;

  /// Reads the reservable study-room catalogue.
  ///
  /// An empty catalogue is only ever the service's own answer that nothing is
  /// currently reservable; a response that did not carry the service's envelope
  /// is an error, never an empty catalogue.
  Future<ReadResult<LibraryRoomCatalog>> catalog() => _sdkCall(
        () async => _libraryRoomCatalog(
          await _handle.libraryRoomCatalogResult(),
        ),
      );

  /// Reads this account's own reservations for one date window.
  ///
  /// [begin] and [end] are `YYYY-MM-DD`. Both are validated inside Rust before
  /// any request, so a reversed, malformed, or over-wide window is refused as
  /// invalid input rather than becoming a service query.
  Future<ReadResult<List<LibraryRoomRecord>>> records({
    required String begin,
    required String end,
  }) =>
      _sdkCall(
        () async => _libraryRoomRecords(
          await _handle.libraryRoomRecordsResult(begin: begin, end: end),
        ),
      );

  /// Reads the signed-in CAB account profile (`GET /ic-web/auth/userInfo`).
  Future<LibraryRoomAccountInfo> accountInfo() => _sdkCall(() async {
        final dto = await _handle.libraryRoomAccountInfo();
        return LibraryRoomAccountInfo(
          accNo: dto.accNo,
          email: dto.email,
          phone: dto.phone,
          hasEmail: dto.hasEmail,
          hasPhone: dto.hasPhone,
        );
      });

  /// Reads real-time study-room availability and existing bookings for a date
  /// (`GET /ic-web/reserve`). [date] may be `YYYY-MM-DD` or `YYYYMMDD`.
  Future<List<LibraryRoomAvailability>> availability({
    required String date,
    BigInt? kindId,
    BigInt? deviceId,
  }) =>
      _sdkCall(() async {
        final items = await _handle.libraryRoomAvailability(
          date: date,
          kindId: kindId,
          deviceId: deviceId,
        );
        return items
            .map(
              (item) => LibraryRoomAvailability(
                deviceId: item.deviceId,
                deviceName: item.deviceName,
                kindId: item.kindId,
                kindName: item.kindName,
                minUsers: item.minUsers,
                maxUsers: item.maxUsers,
                openStart: item.openStart,
                openEnd: item.openEnd,
                minReserveMinutes: item.minReserveMinutes,
                maxReserveMinutes: item.maxReserveMinutes,
                reservations: item.reservations
                    .map(
                      (slot) => LibraryRoomSlot(
                        beginTime: slot.beginTime,
                        endTime: slot.endTime,
                        status: slot.status?.toInt(),
                        title: slot.title,
                      ),
                    )
                    .toList(growable: false),
              ),
            )
            .toList(growable: false);
      });

  /// Searches CAB member accounts by name or student ID (`GET /ic-web/account/getMembers`).
  Future<List<LibraryRoomMemberCandidate>> searchMembers(String query) =>
      _sdkCall(() async {
        final items = await _handle.libraryRoomSearchMembers(query: query);
        return items
            .map(
              (item) => LibraryRoomMemberCandidate(
                accNo: item.accNo,
                name: item.name,
                disabled: item.disabled,
              ),
            )
            .toList(growable: false);
      });

  /// Updates the signed-in CAB account's email and/or phone (`POST /ic-web/account/update`).
  Future<void> updateContact({String? email, String? phone}) =>
      _sdkCall(() async {
        await _handle.libraryRoomUpdateContact(email: email, phone: phone);
      });

  /// Books a CAB study room (`POST /ic-web/reserve`).
  ///
  /// When [applicantAccNo] is omitted or zero, the signed-in account's `accNo`
  /// from `/ic-web/auth/userInfo` is populated automatically.
  Future<LibraryRoomBookReceipt> bookRoom({
    required BigInt deviceId,
    BigInt? applicantAccNo,
    List<BigInt> memberAccNos = const [],
    required String beginTime,
    required String endTime,
    required String topic,
    String? memo,
    String? captcha,
    int sysKind = 1,
    int memberKind = 1,
    int resvProperty = 0,
  }) =>
      _sdkCall(() async {
        final effectiveAccNo = applicantAccNo ?? BigInt.zero;
        final dto = await _handle.libraryRoomBook(
          deviceId: deviceId,
          applicantAccNo: effectiveAccNo,
          memberAccNos: Uint64List.fromList(memberAccNos),
          beginTime: beginTime,
          endTime: endTime,
          topic: topic,
          memo: memo,
          captcha: captcha,
          sysKind: sysKind,
          memberKind: memberKind,
          resvProperty: resvProperty,
        );
        return LibraryRoomBookReceipt(uuid: dto.uuid, resvId: dto.resvId);
      });

  /// Cancels a CAB study-room reservation.
  Future<LibraryRoomCancelReceipt> cancelRoomReservation({
    required String uuid,
    BigInt? resvId,
  }) =>
      _sdkCall(() async {
        final dto = await _handle.libraryRoomCancelReservation(
          uuid: uuid,
          resvId: resvId,
        );
        return LibraryRoomCancelReceipt(uuid: dto.uuid);
      });

  /// The widest reservation window this client will read, in days.
  static const int maxWindowDays = 31;
}

/// Confirmed receipt for booking a CAB study room.
class LibraryRoomBookReceipt {
  const LibraryRoomBookReceipt({this.uuid, this.resvId});

  final String? uuid;
  final BigInt? resvId;
}

/// Confirmed receipt for cancelling a CAB study-room reservation.
class LibraryRoomCancelReceipt {
  const LibraryRoomCancelReceipt({required this.uuid});

  final String uuid;
}

ReadResult<LibraryRoomCatalog> _libraryRoomCatalog(
  native.LibraryRoomCatalogResultDto value,
) =>
    ReadResult(
      data: LibraryRoomCatalog(
        roomCount: value.data.roomCount,
        kinds: value.data.kinds
            .map(
              (kind) => LibraryRoomKind(
                kindId: _platformInt64ToBigInt(kind.kindId),
                kindName: kind.kindName,
                rooms: kind.rooms
                    .map(
                      (room) => LibraryRoom(
                        deviceId: _platformInt64ToBigInt(room.deviceId),
                        name: room.name,
                        minReserveMinutes:
                            _platformInt64ToBigInt(room.minReserveMinutes),
                      ),
                    )
                    .toList(growable: false),
              ),
            )
            .toList(growable: false),
      ),
      metadata: _readMetadata(value.metadata),
    );

ReadResult<List<LibraryRoomRecord>> _libraryRoomRecords(
  native.LibraryRoomRecordsResultDto value,
) =>
    ReadResult(
      data: value.data.records
          .map(
            (record) => LibraryRoomRecord(
              name: record.name,
              deviceName: record.deviceName,
              kindName: record.kindName,
              date: record.date,
              beginTime: record.beginTime,
              endTime: record.endTime,
              members: record.members
                  .map((member) => LibraryRoomMember(name: member.name))
                  .toList(growable: false),
              uuid: record.uuid,
              resvId: record.resvId,
              status: record.status?.toInt(),
            ),
          )
          .toList(growable: false),
      metadata: _readMetadata(value.metadata),
    );
