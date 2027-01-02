// Tests the document journal through its library harness.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

final _journalRows = [
  {
    'id': invoiceId,
    'type': 'trade.sales_invoice',
    'typeLabel': 'Реалізація товарів і послуг',
    'number': 'РН-000012',
    'date': '2026-03-15',
    'status': 'POSTED',
    'deletionMark': false,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': 'Перша поставка',
  },
  {
    'id': paymentId,
    'type': 'cash.bank_receipt',
    'typeLabel': 'Надходження на банківський рахунок',
    'number': 'НБ-000004',
    'date': '2026-03-20',
    'status': 'DRAFT',
    'deletionMark': true,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
    'comment': '',
  },
];

void main() {
  // The line of the filters has room for the switch of the dates with the widths
  // of the real letters.
  setUpAll(loadAppFonts);

  testWidgets('journal: the list, its search, a document opened', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..on('doc.list', (p) => {'items': _journalRows, 'total': 2})
      ..onValue('doc.get', invoiceJson(status: 'POSTED'));
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    expect(journal.table.columnTexts('Внутрішній №'), [
      'РН-000012',
      'НБ-000004',
    ]);
    expect(
      journal.table
          .rowWithText('НБ-000004')
          .cell('Внутрішній №')
          .textStyle
          ?.decoration,
      TextDecoration.lineThrough,
    );
    expect(journal.createButton.label, 'Створити');
    expect(journal.createButton.tooltip, contains('(Ins)'));
    expect(journal.dateMode.labels, isNotEmpty);
    expect(journal.from.text, '01.03.2026');

    await journal.search('Альфа');
    expect(rpc.lastParams('doc.list')['search'], 'Альфа');

    await journal.open('РН-000012');
    expect(app.location, '/documents/$invoiceId');
    expect(app.documentForm.status.label, 'Проведено');
  });

  testWidgets('journal: «Створити» asks for the kind of document', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..on('doc.list', (p) => page([]))
      ..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(tester, rpc, location: '/documents');
    await app.journal.createButton.tap();
    final kinds = app.journal.createTypeDialog;
    expect(kinds.title, 'Вид документа');
    expect(kinds.labels, contains('Реалізація товарів і послуг'));
    await kinds.choose('trade.sales_invoice');
    expect(app.location, '/documents/new/trade.sales_invoice');
  });
}
