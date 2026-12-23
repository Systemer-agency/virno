// At 1280×700, the journal must not cut «Вид документа» and «Контрагент» to a
// few letters while «Стан обліку», empty in most rows, keeps a fixed 210 px
// («Таблиці»).
import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

final _rows = [
  {
    'id': invoiceId,
    'type': 'vat_incoming_invoice',
    'typeLabel': 'Податкова накладна отримана',
    'number': 'ПНО-000012',
    'date': '2026-03-15',
    'status': 'POSTED',
    'deletionMark': false,
    'total': '12440.00',
    r'counterparty$': 'ТОВ «Альфа-Постачання Плюс»',
    'comment': 'Перша поставка',
    'businessState': {
      'code': 'UNCONFIRMED',
      'label': 'Не підтверджена обліковими даними',
      'outcome': 'WARNING',
    },
  },
  {
    'id': paymentId,
    'type': 'cash.bank_receipt',
    'typeLabel': 'Надходження на банківський рахунок',
    'number': 'НБ-000004',
    'date': '2026-03-20',
    'status': 'DRAFT',
    'deletionMark': false,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': '',
  },
];

void main() {
  // The widths of the columns follow their values: measured in the fonts of the
  // program.
  setUpAll(loadAppFonts);
  testWidgets('at 1280×700 the type and the counterparty keep their room; '
      '«Стан обліку» shares the width', (tester) async {
    final rpc = standardRpc()
      ..on('doc.list', (p) => {'items': _rows, 'total': 2});
    final app = await pumpApp(tester, rpc, location: '/documents');
    tester.view.physicalSize = const Size(1280, 700);
    await app.screen.settle();
    final table = app.journal.table;
    final type = table.header('Вид документа').size.width;
    final counterparty = table.header('Контрагент').size.width;
    final state = table.header('Стан обліку').size.width;
    expect(type, greaterThanOrEqualTo(160), reason: 'Вид документа');
    expect(counterparty, greaterThanOrEqualTo(160), reason: 'Контрагент');
    expect(state, lessThan(type), reason: 'a state is a short pill');
    expect(table.scrollsHorizontally, isFalse);
  });
}
