part of '../thukit.dart';

/// Structured severity level for logs emitted by the Rust ThuKit engine.
enum ThuKitLogLevel { trace, debug, info, warn, error }

/// One structured, redacted log record emitted by the Rust ThuKit engine.
class ThuKitLogRecord {
  const ThuKitLogRecord({
    required this.seq,
    required this.timestampMs,
    required this.level,
    required this.source,
    required this.target,
    required this.message,
    this.fieldsJson,
  });

  /// Strictly monotonic sequence number assigned by Rust.
  final int seq;

  /// Unix epoch timestamp in milliseconds (UTC).
  final int timestampMs;

  final ThuKitLogLevel level;
  final String source;
  final String target;
  final String message;
  final String? fieldsJson;

  /// Lazily decodes [fieldsJson] into a map when present and valid JSON.
  Map<String, Object?>? get fields {
    final raw = fieldsJson;
    if (raw == null || raw.isEmpty) return null;
    final decoded = jsonDecode(raw);
    return decoded is Map<String, Object?> ? decoded : null;
  }
}

/// Unified Rust-to-Dart structured logging bridge.
abstract final class ThuKitLogging {
  /// Initializes the native bridge (if needed), attaches or hot-swaps the
  /// Rust log sink, and returns a stream of redacted [ThuKitLogRecord]s.
  ///
  /// Safe to call again after Flutter hot-restart; Rust replaces the previous
  /// sink without installing a duplicate subscriber.
  static Stream<ThuKitLogRecord> initStream({
    ThuKitLogLevel level = ThuKitLogLevel.info,
  }) async* {
    await ThuKit.initialize();
    try {
      await for (final record
          in native.initRustLogging(level: _logLevelToNative(level))) {
        yield _logRecordFromNative(record);
      }
    } on native.SdkErrorDto catch (error) {
      throw ThuKitException._(
        service: error.service,
        code: error.code,
        retryAfterMs: error.retryAfterMs,
        diagnosticId: error.diagnosticId,
      );
    }
  }

  /// Dynamically updates the Rust log level and optional per-module overrides.
  static Future<void> setLevel(
    ThuKitLogLevel level, {
    Map<String, ThuKitLogLevel>? moduleOverrides,
  }) async {
    await ThuKit.initialize();
    await _sdkCall(
      () => native.setRustLogLevel(
        level: _logLevelToNative(level),
        moduleOverrides: moduleOverrides?.map(
          (module, overrideLevel) => MapEntry(
            module,
            _logLevelToNative(overrideLevel),
          ),
        ),
      ),
    );
  }
}

native.LogLevelDto _logLevelToNative(ThuKitLogLevel level) => switch (level) {
      ThuKitLogLevel.trace => native.LogLevelDto.trace,
      ThuKitLogLevel.debug => native.LogLevelDto.debug,
      ThuKitLogLevel.info => native.LogLevelDto.info,
      ThuKitLogLevel.warn => native.LogLevelDto.warn,
      ThuKitLogLevel.error => native.LogLevelDto.error,
    };

ThuKitLogLevel _logLevelFromNative(native.LogLevelDto level) => switch (level) {
      native.LogLevelDto.trace => ThuKitLogLevel.trace,
      native.LogLevelDto.debug => ThuKitLogLevel.debug,
      native.LogLevelDto.info => ThuKitLogLevel.info,
      native.LogLevelDto.warn => ThuKitLogLevel.warn,
      native.LogLevelDto.error => ThuKitLogLevel.error,
    };

ThuKitLogRecord _logRecordFromNative(native.LogRecordDto record) =>
    ThuKitLogRecord(
      seq: record.seq.toInt(),
      timestampMs: record.timestampMs.toInt(),
      level: _logLevelFromNative(record.level),
      source: record.source,
      target: record.target,
      message: record.message,
      fieldsJson: record.fieldsJson,
    );
