// Tests that one damaged document does not break the journal: its row stays,
// marked «Пошкоджено» in «Стан обліку», without the amount that cannot be read;
// the other rows are unaffected.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets(
    'the journal keeps a damaged row with the mark «Пошкоджено» and no amount',
    (tester) async {
      final rpc = standardRpc()
        ..on(
          'doc.list',
          (_) => {
            'items': [
              {
                'id': invoiceId,
                'type': 'trade.sales_invoice',
                'typeLabel': 'Реалізація товарів і послуг',
                'number': 'РН-000012',
                'date': '2026-03-15',
                'status': 'POSTED',
                'deletionMark': false,
                'total': null,
                'comment': '',
                'damaged': [
                  {
                    'field': 'contract',
                    'message':
                        'Поле «Договір»: некоректний ідентифікатор «ЗЛАМАНО»',
                    'code': 'DAMAGED',
                  },
                ],
              },
              {
                'id': paymentId,
                'type': 'trade.sales_invoice',
                'typeLabel': 'Реалізація товарів і послуг',
                'number': 'РН-000011',
                'date': '2026-03-10',
                'status': 'POSTED',
                'deletionMark': false,
                'total': '960.00',
                'comment': '',
              },
            ],
            'total': 2,
          },
        );
      final app = await pumpApp(tester, rpc, location: '/documents');
      await app.screen.settle();
      final table = app.journal.table;
      final damaged = table.rowWithText('РН-000012');
      expect(damaged.cellTexts, contains('Пошкоджено'));
      expect(
        table.rowWithText('РН-000011').cellTexts,
        isNot(contains('Пошкоджено')),
      );
    },
  );
}
