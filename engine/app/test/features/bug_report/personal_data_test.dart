import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/bug_report/personal_data.dart';

void main() {
  group(
    'personal data of a bug report: one rule by the meaning of a field',
    () {
      test('IBAN, РНОКПП, ІПН, phone, e-mail by the key', () {
        expect(
          maskPersonalData({
            'iban': 'UA213223130000026007233566001',
            'counterpartyIban': 'UA21 3223 1300 0002 6007 2335 6600 1',
            'rnokpp': '3111111116',
            'directorRnokpp': '3000000008',
            'ipn': '300000000011',
            'phone': '+380 44 000 0067',
            'email': 'a@example.com',
            'amount': '1234.56',
          }),
          {
            'iban': 'UA21322313***************6001',
            'counterpartyIban': 'UA21322313***************6001',
            'rnokpp': '3********6',
            'directorRnokpp': '3********8',
            'ipn': '3**********1',
            'phone': '+*** ** *** **67',
            'email': '***@***',
            'amount': '1234.56',
          },
        );
      });

      test('names of people; a legal entity keeps its name and its ЄДРПОУ', () {
        expect(
          maskPersonalData({
            'legal': {'name': 'ТОВ «Альфа»', 'edrpou': '14360570'},
            'fop': {'name': 'ФОП Іваненко Іван', 'edrpou': '3111111116'},
            'person': {'kind': 'PERSON', 'name': 'Петренко Олена'},
            'directorName': 'Олег БОНДАРЕНКО',
            'employee': '6f1f0e1a-1111-4c3b-9d10-0a0b0c0d0e0f',
          }),
          {
            'legal': {'name': 'ТОВ «Альфа»', 'edrpou': '14360570'},
            'fop': {'name': 'ФОП І. І.', 'edrpou': '3********6'},
            'person': {'kind': 'PERSON', 'name': 'П. О.'},
            'directorName': 'О. Б.',
            // A reference is not a name.
            'employee': '6f1f0e1a-1111-4c3b-9d10-0a0b0c0d0e0f',
          },
        );
      });

      test('free texts: IBANs, e-mails and 10-digit codes, not amounts', () {
        expect(
          maskText(
            'IBAN «UA21 3223 1300 0002 6007 2335 6600 1»: сума; РНОКПП '
            '3111111116 (a@b.ua), сума 1234567890.00, id 12345678901',
          ),
          'IBAN «UA21322313***************6001»: сума; РНОКПП 3********6 '
          '(***@***), сума 1234567890.00, id 12345678901',
        );
      });
    },
  );
}
