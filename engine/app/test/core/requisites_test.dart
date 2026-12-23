import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/requisites.dart';

/// The check digits of Ukrainian identification details.
void main() {
  group('ЄДРПОУ', () {
    test('real codes are valid', () {
      expect(edrpouWarning('14360570'), isNull);
      expect(edrpouWarning('00032106'), isNull);
    });

    test('a wrong check digit is a warning with the expected digit', () {
      expect(edrpouCheckDigit('34554321'), 5);
      expect(
        edrpouWarning('34554321'),
        'Контрольний розряд не збігається — перевірте код',
      );
    });

    test('the second pass with weights + 2', () {
      expect(edrpouCheckDigit('30000005'), 5);
      expect(edrpouWarning('30000005'), isNull);
      expect(edrpouCheckDigit('40000081'), 1);
      expect(edrpouWarning('40000081'), isNull);
    });

    test('corrected fictitious demo codes', () {
      for (final code in [
        '34554325',
        '43997005',
        '46666660',
        '41111115',
        '45555551',
        '42222224',
        '44444442',
        '43333333',
      ]) {
        expect(edrpouWarning(code), isNull, reason: code);
      }
    });

    test('format', () {
      expect(edrpouWarning(''), isNull);
      expect(edrpouWarning('1234567'), 'Код ЄДРПОУ має містити 8 цифр');
    });
  });

  group('РНОКПП', () {
    test('Euclidean remainder of a negative sum', () {
      expect(rnokppCheckDigit('3000000008'), 8);
      expect(rnokppWarning('3000000008'), isNull);
    });

    test('examples', () {
      expect(rnokppCheckDigit('3111111111'), 6);
      expect(rnokppWarning('3111111111'), isNotNull);
      expect(rnokppWarning('3111111116'), isNull);
      expect(rnokppWarning('1234567899'), isNull);
      expect(rnokppWarning('12345'), 'РНОКПП має містити 10 цифр');
    });
  });
}
