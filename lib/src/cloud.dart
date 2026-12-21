part of '../thukit.dart';

/// Authentication mode for Tsinghua Cloud (Seafile Pro) requests.
enum CloudAuthMode {
  sessionCookie('session_cookie'),
  token('token'),
  bearer('bearer'),
  anonymous('anonymous');

  const CloudAuthMode(this.wireValue);
  final String wireValue;
}

/// Permissions attached to a Seafile share link.
class CloudSharePermissions {
  const CloudSharePermissions({
    this.canEdit = false,
    this.canDownload = true,
    this.canUpload = false,
  });

  final bool canEdit;
  final bool canDownload;
  final bool canUpload;
}

/// Result of downloading a Tsinghua Cloud file directly to local disk.
class CloudFileDownload {
  const CloudFileDownload({
    required this.repoId,
    required this.path,
    required this.fileName,
    required this.savePath,
    required this.bytesWritten,
    required this.generatedAt,
    required this.source,
    required this.status,
  });

  final String repoId;
  final String path;
  final String fileName;
  final String savePath;
  final BigInt bytesWritten;
  final String generatedAt;
  final String source;
  final String status;
}

/// Tsinghua Cloud (Seafile Pro) library browsing, file management, share-link,
/// and sync client (`cloud.tsinghua.edu.cn`).
class CloudClient {
  CloudClient._(
    this._handle, {
    CloudAuthMode authMode = CloudAuthMode.sessionCookie,
    String? authToken,
    String? csrfToken,
  })  : _authMode = authMode,
        _authToken = authToken,
        _csrfToken = csrfToken;

  final native.ClientHandle _handle;
  final CloudAuthMode _authMode;
  final String? _authToken;
  final String? _csrfToken;

  /// Returns a handle configured with an explicit [CloudAuthMode].
  CloudClient withAuth(CloudAuthMode authMode, {String? token}) =>
      CloudClient._(
        _handle,
        authMode: authMode,
        authToken: token,
        csrfToken: _csrfToken,
      );

  /// Returns a handle authenticated with a Seafile API token
  /// (`Authorization: Token <token>`).
  CloudClient withToken(String token) =>
      withAuth(CloudAuthMode.token, token: token);

  /// Returns a handle authenticated with a bearer token
  /// (`Authorization: Bearer <token>`).
  CloudClient withBearer(String token) =>
      withAuth(CloudAuthMode.bearer, token: token);

  /// Returns an unauthenticated handle (for public endpoints such as
  /// [serverInfo]).
  CloudClient anonymous() => withAuth(CloudAuthMode.anonymous);

  /// Returns a handle configured with an `X-CSRFToken` header for
  /// session-cookie write requests.
  CloudClient withCsrfToken(String csrfToken) => CloudClient._(
        _handle,
        authMode: _authMode,
        authToken: _authToken,
        csrfToken: csrfToken,
      );

  /// Fetches public Seafile server metadata (`GET /api2/server-info/`).
  Future<Map<String, dynamic>> serverInfo() async {
    final raw = await _sdkCall(
      () => _handle.cloudServerInfoJson(
        authMode: _authMode.wireValue,
        authToken: _authToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Policy-aware cached variant of [serverInfo] backed by Rust ServiceCache.
  Future<ReadResult<Map<String, dynamic>>> serverInfoWithPolicy({
    ReadPolicy policy = ReadPolicy.preferFreshCache,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudServerInfoWithPolicyJson(
        authMode: _authMode.wireValue,
        authToken: _authToken,
        policy: _readPolicyDto(policy),
      ),
    );
    return _decodeJsonReadResult(raw, (d) => d as Map<String, dynamic>);
  }

  /// Lists accessible Seafile libraries (`GET /api2/repos/`).
  Future<List<Map<String, dynamic>>> repos() async {
    final raw = await _sdkCall(
      () => _handle.cloudReposJson(
        authMode: _authMode.wireValue,
        authToken: _authToken,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Lists entries inside [path] of library [repoId].
  Future<List<Map<String, dynamic>>> listDir({
    required String repoId,
    String path = '/',
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudListDirJson(
        repoId: repoId,
        path: path,
        authMode: _authMode.wireValue,
        authToken: _authToken,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Searches files across all libraries or within [repoId].
  Future<Map<String, dynamic>> searchFiles({
    required String query,
    String? repoId,
    int? page,
    int? perPage,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudSearchFilesJson(
        query: query,
        repoId: repoId,
        page: page,
        perPage: perPage,
        authMode: _authMode.wireValue,
        authToken: _authToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Resolves a temporary direct download URL for a file.
  Future<String> downloadLink({
    required String repoId,
    required String path,
    bool reuse = false,
  }) =>
      _sdkCall(
        () => _handle.cloudDownloadLink(
          repoId: repoId,
          path: path,
          reuse: reuse,
          authMode: _authMode.wireValue,
          authToken: _authToken,
        ),
      );

  /// Downloads a file from Tsinghua Cloud directly to [savePath] on local disk.
  Future<CloudFileDownload> downloadFile({
    required String repoId,
    required String path,
    required String savePath,
  }) =>
      _sdkCall(() async {
        final dto = await _handle.cloudDownloadFile(
          repoId: repoId,
          path: path,
          savePath: savePath,
        );
        return CloudFileDownload(
          repoId: dto.repoId,
          path: dto.path,
          fileName: dto.fileName,
          savePath: dto.savePath,
          bytesWritten: dto.bytesWritten,
          generatedAt: dto.generatedAt,
          source: dto.source,
          status: dto.status,
        );
      });

  /// Lists share links, optionally filtered by [repoId] and [path].
  Future<List<Map<String, dynamic>>> shareLinks({
    String? repoId,
    String? path,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudShareLinksJson(
        repoId: repoId,
        path: path,
        authMode: _authMode.wireValue,
        authToken: _authToken,
      ),
    );
    return _decodeJsonMapList(jsonDecode(raw));
  }

  /// Creates a new directory at [path] inside library [repoId].
  Future<Map<String, dynamic>> createDir({
    required String repoId,
    required String path,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudCreateDirJson(
        repoId: repoId,
        path: path,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Deletes a directory at [path] inside library [repoId].
  Future<Map<String, dynamic>> deleteDir({
    required String repoId,
    required String path,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudDeleteDirJson(
        repoId: repoId,
        path: path,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Deletes a file at [path] inside library [repoId].
  Future<Map<String, dynamic>> deleteFile({
    required String repoId,
    required String path,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudDeleteFileJson(
        repoId: repoId,
        path: path,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Renames a file or directory at [path] inside library [repoId].
  Future<Map<String, dynamic>> renameEntry({
    required String repoId,
    required String path,
    required String newName,
    required bool isDir,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudRenameEntryJson(
        repoId: repoId,
        path: path,
        newName: newName,
        isDir: isDir,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Obtains a temporary Seafile upload link for [parentDir] in [repoId].
  Future<String> getUploadLink({
    required String repoId,
    String parentDir = '/',
  }) =>
      _sdkCall(
        () => _handle.cloudGetUploadLink(
          repoId: repoId,
          parentDir: parentDir,
          authMode: _authMode.wireValue,
          authToken: _authToken,
          csrfToken: _csrfToken,
        ),
      );

  /// Uploads raw file bytes to an [uploadLink] obtained from [getUploadLink].
  Future<Map<String, dynamic>> uploadFileBytes({
    required String uploadLink,
    String parentDir = '/',
    required String filename,
    required List<int> bytes,
    bool replace = true,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudUploadFileBytesJson(
        uploadLink: uploadLink,
        parentDir: parentDir,
        filename: filename,
        bytes: bytes,
        replace: replace,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Creates a share link for a file or directory in [repoId].
  Future<Map<String, dynamic>> createShareLink({
    required String repoId,
    required String path,
    String? password,
    int? expireDays,
    CloudSharePermissions? permissions,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudCreateShareLinkJson(
        repoId: repoId,
        path: path,
        password: password,
        expireDays: expireDays,
        canEdit: permissions?.canEdit,
        canDownload: permissions?.canDownload,
        canUpload: permissions?.canUpload,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Deletes an existing share link by [token].
  Future<Map<String, dynamic>> deleteShareLink(String token) async {
    final raw = await _sdkCall(
      () => _handle.cloudDeleteShareLinkJson(
        token: token,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Compares local files in [localSyncDir] against the remote Cloud sync
  /// repository.
  Future<Map<String, dynamic>> inspectSyncDiff({
    required String localSyncDir,
    String? repoIdOverride,
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudInspectSyncDiffJson(
        localSyncDir: localSyncDir,
        repoIdOverride: repoIdOverride,
        authMode: _authMode.wireValue,
        authToken: _authToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Pushes selected (or all modified) local files from [localSyncDir] to
  /// Cloud sync.
  Future<Map<String, dynamic>> pushSync({
    required String localSyncDir,
    String? repoIdOverride,
    List<String> relativePaths = const [],
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudPushSyncJson(
        localSyncDir: localSyncDir,
        repoIdOverride: repoIdOverride,
        relativePaths: relativePaths,
        authMode: _authMode.wireValue,
        authToken: _authToken,
        csrfToken: _csrfToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }

  /// Pulls selected (or all remote-newer) files from Cloud sync into
  /// [localSyncDir].
  Future<Map<String, dynamic>> pullSync({
    required String localSyncDir,
    String? repoIdOverride,
    List<String> relativePaths = const [],
  }) async {
    final raw = await _sdkCall(
      () => _handle.cloudPullSyncJson(
        localSyncDir: localSyncDir,
        repoIdOverride: repoIdOverride,
        relativePaths: relativePaths,
        authMode: _authMode.wireValue,
        authToken: _authToken,
      ),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }
}
