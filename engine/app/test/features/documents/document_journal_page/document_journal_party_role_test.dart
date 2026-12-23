// Tests that the journal names the role of the counterparty in each document
// («Покупець», «Постачальник») when the server sends it next to the
// counterparty of the row (`counterparty$role$`); with an older server the
// journal is unchanged.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

JsonMap _row(String id, String number, {String? role, String? roleLabel}) => {
  'id': id,
  'type': 'cash.bank_payment',
  'typeLabel': 'Списання з банківського рахунку',
  'number': number,
  'date': '2026-03-20',
  'status': 'POSTED',
  'deletionMark': false,
  'total': '1440.00',
  'counterparty': alphaId,
  r'counterparty$': 'ТОВ «Альфа»',
  r'counterparty$role': ?role,
  r'counterparty$role$': ?roleLabel,
  'comment': '',
};

void main() {
  testWidgets('a column «Роль» with the role of the counterparty', (
    tester,
  ) async {
    final rows = [
      _row(invoiceId, 'СБ-000001', role: 'SUPPLIER', roleLabel: 'Постачальник'),
      _row(paymentId, 'СБ-000002', role: 'BUYER', roleLabel: 'Покупець'),
    ];
    final rpc = standardRpc()
      ..on('doc.list', (p) => {'items': rows, 'total': rows.length});
    final app = await pumpApp(tester, rpc, location: '/documents');
    final table = app.journal.table;
    final columns = table.columns;
    expect(columns.indexOf('Роль'), columns.indexOf('Контрагент') + 1);
    expect(table.rowWithText('СБ-000001').cellTexts, contains('Постачальник'));
    expect(table.rowWithText('СБ-000002').cellTexts, contains('Покупець'));
  });

  testWidgets('an older server: no roles, no column', (tester) async {
    final rows = [_row(invoiceId, 'СБ-000001')];
    final rpc = standardRpc()
      ..on('doc.list', (p) => {'items': rows, 'total': rows.length});
    final app = await pumpApp(tester, rpc, location: '/documents');
    expect(app.journal.table.columns, isNot(contains('Роль')));
    expect(app.journal.table.columns, contains('Контрагент'));
  });
}
