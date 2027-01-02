// A short date or month typed into a cell of a tabular section (`3112`, `7`) is
// completed from the working period (the month of the server's business date
// when it is in the period), as in a header field, not from the clock of the
// device.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart'
    show refKeepsTypedKeys;

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

/// The sales invoice with a date and a month column in its goods table.
FakeRpc _rpc() {
  final meta = deepCopyMap(salesInvoiceMeta);
  final goods = asJsonMap(asJsonList(meta['tables']).first);
  goods['fields'] = [
    ...asJsonList(goods['fields']),
    {'name': 'shipDate', 'label': 'Відвантажено', 'kind': 'DATE'},
    {'name': 'month', 'label': 'Місяць', 'kind': 'PERIOD'},
  ];
  final doc = invoiceJson();
  final row = asJsonMap(asJsonList(asJsonMap(doc['tables'])['goods']).first);
  row['shipDate'] = '2024-01-10';
  row['month'] = '2024-01';
  return standardRpc()
    // A business date outside the working period of the app (March 2026,
    // `pumpApp`): the working period completes, not the business date nor
    // the device clock.
    ..onValue('system.info.get', {
      'version': '0.1.0',
      'dbPath': 'demo.db',
      'modules': <JsonMap>[],
      'today': '2025-06-10',
    })
    ..onValue('meta.documentTypes', [meta, ...documentTypes.skip(1)])
    ..onValue('doc.get', doc);
}

JsonMap _sentRow(FakeRpc rpc) {
  final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
  return asJsonMap(asJsonList(asJsonMap(sent['tables'])['goods']).single);
}

void main() {
  testWidgets('a short date in a cell takes the year of the working period', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    expect(goods.cell(0, 'Відвантажено').text, '10.01.2024');
    await goods.typeInto(0, 'Відвантажено', '3112');
    expect(_sentRow(rpc)['shipDate'], '2026-12-31');
    expect(goods.cell(0, 'Відвантажено').text, '31.12.2026');
  });

  testWidgets('a bare day in a cell takes the month of the working period', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    expect(goods.cell(0, 'Відвантажено').text, '10.01.2024');
    await goods.typeInto(0, 'Відвантажено', '7');
    expect(_sentRow(rpc)['shipDate'], '2026-03-07');
  });

  testWidgets('a bare month in a cell takes the year of the working period', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      // The test font is wide: the last column needs the room of the menu.
      foldedMenu: true,
    );
    final goods = app.documentForm.table('goods');
    expect(goods.cell(0, 'Місяць').text, '01.2024');
    await goods.typeInto(0, 'Місяць', '7');
    expect(_sentRow(rpc)['month'], '2026-07');
  });

  // The same in a cell: after Enter in a date cell, the editor of the next cell
  // takes the keys immediately, but the browser keeps typing into the input of
  // the date cell until the engine moves it.
  group('on the web', () {
    setUp(() => refKeepsTypedKeys = true);
    tearDown(() => refKeepsTypedKeys = false);

    testWidgets('the digits typed right after Enter in a date cell stay in '
        'the next cell, though the browser typed some into the input of the '
        'date', (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final goods = app.documentForm.table('goods');
      await goods.typeInto(0, 'Відвантажено', '3112');
      expect(goods.currentColumn, 'Місяць');
      // «0» starts the edit (the grid types it), and a frame later the editor
      // has the framework focus; the text of «7» goes to the input of
      // «Відвантажено», and «2026» arrives before the next task.
      await typeBeforeTheNextTask(goods, '0');
      await typeBeforeTheNextTask(
        goods,
        '72026',
        keyOnly: {0},
        inputOf: 'table:goods/0/field:shipDate',
      );
      expect(goods.editorText, '072026');
      await goods.keys.enter();
      await goods.settle();
      expect(_sentRow(rpc)['month'], '2026-07');
    });
  });
}
