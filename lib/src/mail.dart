part of '../thukit.dart';

/// Request payload for composing and sending an email or saving a draft.
class MailComposeRequest {
  const MailComposeRequest({
    this.account,
    this.to = const [],
    this.cc = const [],
    this.bcc = const [],
    required this.subject,
    required this.content,
    this.isHtml = false,
    this.draftId,
  });

  final String? account;
  final List<String> to;
  final List<String> cc;
  final List<String> bcc;
  final String subject;
  final String content;
  final bool isHtml;
  final String? draftId;
}

/// Tsinghua Student Mail (Coremail XT5) folder, message, compose, and batch
/// mutation client (`mails.tsinghua.edu.cn`).
class MailClient {
  MailClient._(this._handle, {String? sid}) : _sid = sid;

  final native.ClientHandle _handle;
  final String? _sid;

  /// Returns a handle bound to the Coremail session identifier [sid].
  MailClient withSid(String sid) => MailClient._(_handle, sid: sid);

  String _resolveSid(String? sid) => sid ?? _sid ?? '';

  /// Lists all mailbox folders.
  Future<List<Map<String, dynamic>>> folders({String? sid}) async {
    final raw = await _sdkCall(
      () => _handle.mailFoldersJson(sid: _resolveSid(sid)),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Lists messages in [folderId] starting at [start] with page size [limit].
  Future<Map<String, dynamic>> messages({
    required int folderId,
    int start = 0,
    int limit = 20,
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailMessagesJson(
        sid: _resolveSid(sid),
        folderId: platformInt64FromBigInt(BigInt.from(folderId)),
        start: start,
        limit: limit,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Reads a single message by [messageId], optionally marking it read.
  Future<Map<String, dynamic>> readMessage({
    required String messageId,
    bool markRead = false,
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailReadMessageJson(
        sid: _resolveSid(sid),
        messageId: messageId,
        markRead: markRead,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Fetches user mailbox attributes (`user:getAttrs`).
  Future<Map<String, dynamic>> userAttrs({String? sid}) async {
    final raw = await _sdkCall(
      () => _handle.mailUserAttrsJson(sid: _resolveSid(sid)),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Composes and sends a new email message (`mbox:compose` with `deliver`).
  Future<Map<String, dynamic>> composeAndSend(
    MailComposeRequest request, {
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailComposeAndSendJson(
        sid: _resolveSid(sid),
        account: request.account,
        to: request.to,
        cc: request.cc,
        bcc: request.bcc,
        subject: request.subject,
        content: request.content,
        isHtml: request.isHtml,
        draftId: request.draftId,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Saves a composed email as a draft (`mbox:compose` with `save`).
  Future<Map<String, dynamic>> saveDraft(
    MailComposeRequest request, {
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailSaveDraftJson(
        sid: _resolveSid(sid),
        account: request.account,
        to: request.to,
        cc: request.cc,
        bcc: request.bcc,
        subject: request.subject,
        content: request.content,
        isHtml: request.isHtml,
        draftId: request.draftId,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Marks one or more messages as read or unread.
  Future<Map<String, dynamic>> markRead({
    required List<String> mids,
    required bool read,
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailMarkReadJson(
        sid: _resolveSid(sid),
        mids: mids,
        read: read,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Marks one or more messages as flagged (starred) or unflagged.
  Future<Map<String, dynamic>> markFlagged({
    required List<String> mids,
    required bool flagged,
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailMarkFlaggedJson(
        sid: _resolveSid(sid),
        mids: mids,
        flagged: flagged,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Moves one or more messages to [targetFid].
  Future<Map<String, dynamic>> moveMessages({
    required List<String> mids,
    required int targetFid,
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailMoveMessagesJson(
        sid: _resolveSid(sid),
        mids: mids,
        targetFid: platformInt64FromBigInt(BigInt.from(targetFid)),
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Deletes one or more messages (moving to Trash or permanently deleting).
  Future<Map<String, dynamic>> deleteMessages({
    required List<String> mids,
    bool permanent = false,
    String? sid,
  }) async {
    final raw = await _sdkCall(
      () => _handle.mailDeleteMessagesJson(
        sid: _resolveSid(sid),
        mids: mids,
        permanent: permanent,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }
}
