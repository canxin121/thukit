import 'package:flutter_test/flutter_test.dart';
import 'package:thukit/src/int64.dart';
import 'package:thukit/src/rust/sdk_api.dart' as native;
import 'package:thukit/src/second_factor_method.dart';
import 'package:thukit/thukit.dart';

void main() {
  group('platformInt64FromBigInt', () {
    test('accepts zero and inclusive signed 64-bit bounds', () {
      expect(platformInt64FromBigInt(BigInt.zero).toInt(), 0);
      expect(
        platformInt64FromBigInt(BigInt.parse('-9223372036854775808')).toInt(),
        -9223372036854775808,
      );
      expect(
        platformInt64FromBigInt(BigInt.parse('9223372036854775807')).toInt(),
        9223372036854775807,
      );
    });

    test('rejects out-of-range BigInt values without truncation', () {
      expect(
        () => platformInt64FromBigInt(BigInt.parse('9223372036854775808')),
        throwsArgumentError,
      );
      expect(
        () => platformInt64FromBigInt(BigInt.parse('-9223372036854775809')),
        throwsArgumentError,
      );
    });
  });

  group('SecondFactorMethod mapping', () {
    test('maps known server wire names and keeps unknown explicit', () {
      expect(secondFactorMethodFromServer('sms'), SecondFactorMethod.sms);
      expect(secondFactorMethodFromServer('wechat'), SecondFactorMethod.wechat);
      expect(secondFactorMethodFromServer('mobile'), SecondFactorMethod.mobile);
      expect(secondFactorMethodFromServer('totp'), SecondFactorMethod.totp);
      expect(
        secondFactorMethodFromServer('hardware_key'),
        SecondFactorMethod.unknown,
      );
      expect(secondFactorMethodFromServer(''), SecondFactorMethod.unknown);
    });

    test('converts supported methods to bridge enum and rejects unknown', () {
      expect(
        secondFactorMethodToBridge(SecondFactorMethod.sms),
        native.SecondFactorMethodDto.sms,
      );
      expect(
        secondFactorMethodToBridge(SecondFactorMethod.wechat),
        native.SecondFactorMethodDto.wechat,
      );
      expect(
        secondFactorMethodToBridge(SecondFactorMethod.mobile),
        native.SecondFactorMethodDto.mobile,
      );
      expect(
        secondFactorMethodToBridge(SecondFactorMethod.totp),
        native.SecondFactorMethodDto.totp,
      );
      expect(
        () => secondFactorMethodToBridge(SecondFactorMethod.unknown),
        throwsArgumentError,
      );
    });
  });

  group('Phonebook DTO JSON decoding', () {
    test('decodes plain-string company_type including Other codes', () {
      final standard = PhonebookTopUnit.fromJson(<String, dynamic>{
        'name': '教务处',
        'company_type': 'department',
        'company_type_code': '1',
      });
      expect(standard.name, '教务处');
      expect(standard.companyType, 'department');
      expect(standard.companyTypeCode, '1');

      final otherPlain = PhonebookTopUnit.fromJson(<String, dynamic>{
        'name': '其他单位',
        'company_type': '5',
        'company_type_code': '5',
      });
      expect(otherPlain.companyType, '5');
    });

    test('defensively unwraps legacy tagged {other: code} company_type', () {
      final legacyUnit = PhonebookTopUnit.fromJson(<String, dynamic>{
        'name': '兼容单位',
        'company_type': <String, dynamic>{'other': '5'},
        'company_type_code': '5',
      });
      expect(legacyUnit.companyType, '5');

      final legacyEntry = PhonebookEntry.fromJson(<String, dynamic>{
        'one_company_name': '测试单位',
        'phone1': '62780000',
        'company_type': <String, dynamic>{'other': '9'},
      });
      expect(legacyEntry.oneCompanyName, '测试单位');
      expect(legacyEntry.phone1, '62780000');
      expect(legacyEntry.companyType, '9');
    });

    test('handles missing optional fields cleanly', () {
      final unit = PhonebookTopUnit.fromJson(<String, dynamic>{});
      expect(unit.name, '');
      expect(unit.companyType, '');
      expect(unit.companyTypeCode, '');

      final entry = PhonebookEntry.fromJson(<String, dynamic>{});
      expect(entry.companyType, isNull);
      expect(entry.phone1, isNull);
    });
  });

  group('HospitalMedicineCategory wire values', () {
    test('matches Rust engine snake_case contract', () {
      expect(
        HospitalMedicineCategory.westernMedicine.wireValue,
        'western_medicine',
      );
      expect(
        HospitalMedicineCategory.chinesePatentMedicine.wireValue,
        'chinese_patent_medicine',
      );
      expect(
        HospitalMedicineCategory.chineseHerbalMedicine.wireValue,
        'chinese_herbal_medicine',
      );
    });
  });

  group('Student capabilities DTO JSON decoding', () {
    test('decodes StudentIdentitySnapshot and ApiCapabilityStatus from Rust JSON', () {
      final snap = StudentIdentitySnapshot.fromJson(<String, dynamic>{
        'kind': 'graduate',
        'source': 'info_profile',
        'student_id': '2024210001',
        'identity_type_label': '硕士研究生',
      });
      expect(snap.kind, StudentKind.graduate);
      expect(snap.source, 'info_profile');
      expect(snap.studentId, '2024210001');
      expect(snap.identityTypeLabel, '硕士研究生');

      final cap = ApiCapabilityStatus.fromJson(<String, dynamic>{
        'id': 'physical_exam_result',
        'domain': 'physical_exam',
        'display_name': '体测成绩',
        'surface': 'native_api',
        'audience': 'undergraduate_only',
        'available': false,
        'reason': 'requires_undergraduate',
      });
      expect(cap.id, 'physical_exam_result');
      expect(cap.domain, 'physical_exam');
      expect(cap.displayName, '体测成绩');
      expect(cap.surface, 'native_api');
      expect(cap.audience, StudentAudience.undergraduateOnly);
      expect(cap.available, isFalse);
      expect(cap.reason, 'requires_undergraduate');
    });
  });
}
