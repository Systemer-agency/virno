import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/validation/iban.dart';
import 'package:oblik/core/validation/livr_messages.dart';
import 'package:oblik/core/validation/livr_rules.dart';

void main() {
  group('the one IBAN policy (LIVR rules)', () {
    test('valid IBANs pass, typed in groups or in lower case', () {
      expect(ibanError('UA213223130000026007233566001'), isNull);
      expect(ibanError('ua21 3223 1300 0002 6007 2335 6600 1'), isNull);
      expect(ibanError('UA903052992990004149123456789'), isNull);
      expect(ibanError('DE89370400440532013000'), isNull);
      expect(ibanError(''), isNull);
    });

    test('the texts name the value, as the server does', () {
      expect(
        ibanError('UA213223130000026007233566002'),
        'IBAN «UA21 3223 1300 0002 6007 2335 6600 2»: контрольна сума не '
        'збігається (ISO 13616, mod 97) — перевірте цифри',
      );
      expect(
        ibanError('26000000012345678901'),
        startsWith('«2600 0000 0123 4567 8901» не є номером IBAN'),
      );
      // A checksum may hold by chance, the length of a Ukrainian IBAN not.
      expect(
        ibanError('UA0000026007233566001'),
        contains('містить 21 знак, а IBAN українського банку — 29 знаків'),
      );
      expect(
        ibanError('UA17300001000002600700000000'),
        contains('містить 28 знаків'),
      );
    });

    test('the rules published by the server are used when given', () {
      final rules = catalogFieldRules({
        'data': {
          'nested_object': {'iban': ibanFieldRules},
        },
      }, 'iban');
      expect(rules, ibanFieldRules);
      expect(ibanError('UA18300001', rules: rules), contains('містить'));
      expect(catalogFieldRules(null, 'iban'), isNull);
    });

    test('a catalog schema with the rules reports the IBAN text', () {
      final v = apiValidator({'iban': ibanFieldRules})!;
      final r = v.validate({'iban': 'UA213223130000026007233566002'});
      expect(r.isValid, isFalse);
      expect(
        livrProblem(
          'WRONG_IBAN',
          ibanFieldRules,
          'UA213223130000026007233566002',
          null,
        ),
        contains('контрольна сума не збігається'),
      );
    });
  });
}
