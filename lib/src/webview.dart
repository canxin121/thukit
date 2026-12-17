part of '../thukit.dart';

/// Canonical WebView-only entry metadata for one high-risk campus flow.
class CampusWebViewEntry {
  const CampusWebViewEntry({
    required this.key,
    required this.displayName,
    required this.displayNameKey,
    required this.category,
    required this.url,
  });

  final String key;
  final String displayName;
  final String displayNameKey;
  final String category;
  final String url;
}

/// Static lookup for the 78 canonical high-risk WebView-only campus flows.
abstract final class CampusWebViewCatalog {
  /// Returns all 78 canonical WebView-only entries.
  static Future<List<CampusWebViewEntry>> entries() async {
    await ThuKit.initialize();
    final raw = await native.canonicalWebviewEntries();
    return raw
        .map(
          (entry) => CampusWebViewEntry(
            key: entry.key,
            displayName: entry.displayName,
            displayNameKey: entry.displayNameKey,
            category: entry.category,
            url: entry.url,
          ),
        )
        .toList(growable: false);
  }

  /// Resolves the canonical WebView-only URL for one flow key, or `null` if unknown.
  static Future<String?> urlFor(String flowKey) async {
    await ThuKit.initialize();
    return native.canonicalWebviewUrl(flowKey: flowKey);
  }
}

/// Domain-allowlisted WebView session handoff backed by a [ThuKitClient].
class WebViewClient {
  WebViewClient._(this._handle);

  final native.ClientHandle _handle;

  /// Prepares a WebView session handoff for `targetUrl`, returning a decoded
  /// camelCase JSON map (`targetUrl`, `authenticated`, `cookies`, `note`).
  Future<Map<String, dynamic>> prepareSession({
    required String targetUrl,
  }) async {
    final raw = await _sdkCall(
      () => _handle.prepareWebviewSessionJson(targetUrl: targetUrl),
    );
    return jsonDecode(raw) as Map<String, dynamic>;
  }
}
