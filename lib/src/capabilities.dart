part of '../thukit.dart';

/// Canonical student identity kind used for API capability gating.
enum StudentKind {
  undergraduate,
  graduate,
  unknown;

  static StudentKind fromJsonValue(String? raw) => switch (raw) {
        'undergraduate' => StudentKind.undergraduate,
        'graduate' => StudentKind.graduate,
        _ => StudentKind.unknown,
      };

  String toJsonValue() => switch (this) {
        StudentKind.undergraduate => 'undergraduate',
        StudentKind.graduate => 'graduate',
        StudentKind.unknown => 'unknown',
      };
}

/// Target student audience supported by an API or WebView flow.
enum StudentAudience {
  allStudents,
  undergraduateOnly,
  graduateOnly;

  static StudentAudience fromJsonValue(String? raw) => switch (raw) {
        'undergraduate_only' => StudentAudience.undergraduateOnly,
        'graduate_only' => StudentAudience.graduateOnly,
        _ => StudentAudience.allStudents,
      };

  String toJsonValue() => switch (this) {
        StudentAudience.allStudents => 'all_students',
        StudentAudience.undergraduateOnly => 'undergraduate_only',
        StudentAudience.graduateOnly => 'graduate_only',
      };
}

/// Snapshot of the currently resolved student identity and its provenance.
class StudentIdentitySnapshot {
  const StudentIdentitySnapshot({
    required this.kind,
    required this.source,
    this.studentId,
    this.identityTypeLabel,
  });

  factory StudentIdentitySnapshot.fromJson(Map<String, dynamic> json) =>
      StudentIdentitySnapshot(
        kind: StudentKind.fromJsonValue(json['kind'] as String?),
        source: json['source'] as String? ?? 'unknown',
        studentId: json['student_id'] as String?,
        identityTypeLabel: json['identity_type_label'] as String?,
      );

  final StudentKind kind;
  final String source;
  final String? studentId;
  final String? identityTypeLabel;

  Map<String, dynamic> toJson() => <String, dynamic>{
        'kind': kind.toJsonValue(),
        'source': source,
        if (studentId != null) 'student_id': studentId,
        if (identityTypeLabel != null) 'identity_type_label': identityTypeLabel,
      };

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is StudentIdentitySnapshot &&
          kind == other.kind &&
          source == other.source &&
          studentId == other.studentId &&
          identityTypeLabel == other.identityTypeLabel;

  @override
  int get hashCode => Object.hash(kind, source, studentId, identityTypeLabel);

  @override
  String toString() =>
      'StudentIdentitySnapshot(kind: $kind, source: $source, studentId: $studentId, identityTypeLabel: $identityTypeLabel)';
}

/// Evaluated availability status for a capability given the current student identity.
class ApiCapabilityStatus {
  const ApiCapabilityStatus({
    required this.id,
    required this.domain,
    required this.displayName,
    required this.surface,
    required this.audience,
    required this.available,
    this.reason,
  });

  factory ApiCapabilityStatus.fromJson(Map<String, dynamic> json) =>
      ApiCapabilityStatus(
        id: json['id'] as String? ?? '',
        domain: json['domain'] as String? ?? 'unknown',
        displayName: json['display_name'] as String? ?? '',
        surface: json['surface'] as String? ?? 'native_api',
        audience: StudentAudience.fromJsonValue(json['audience'] as String?),
        available: json['available'] as bool? ?? true,
        reason: json['reason'] as String?,
      );

  final String id;
  final String domain;
  final String displayName;
  final String surface;
  final StudentAudience audience;
  final bool available;
  final String? reason;

  Map<String, dynamic> toJson() => <String, dynamic>{
        'id': id,
        'domain': domain,
        'display_name': displayName,
        'surface': surface,
        'audience': audience.toJsonValue(),
        'available': available,
        if (reason != null) 'reason': reason,
      };

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is ApiCapabilityStatus &&
          id == other.id &&
          domain == other.domain &&
          displayName == other.displayName &&
          surface == other.surface &&
          audience == other.audience &&
          available == other.available &&
          reason == other.reason;

  @override
  int get hashCode =>
      Object.hash(id, domain, displayName, surface, audience, available, reason);

  @override
  String toString() =>
      'ApiCapabilityStatus(id: $id, domain: $domain, audience: $audience, available: $available, reason: $reason)';
}
