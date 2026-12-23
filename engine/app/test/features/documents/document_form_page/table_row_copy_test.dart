// Tests that F9 in a table part copies the current row: the copy appears right
// below it with every value, the cursor is on the copy in the same column, and
// the server recalculates the document. For example, in «Початкові дані для
// середнього заробітку», a filled row followed by Esc and F9 must not leave the
// table with one row.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..on('doc.save', (p) {
    final doc = recalcInvoice(asJsonMap(p['doc']));
    return {...doc, 'version': ((doc['version'] as int?) ?? 0) + 1};
  });

List<JsonMap> _savedGoods(FakeRpc rpc) {
  final doc = asJsonMap(rpc.lastParams('doc.save')['doc']);
  return [
    for (final r in asJsonList(asJsonMap(doc['tables'])['goods'])) asJsonMap(r),
  ];
}

void main() {
  testWidgets('F9 copies the row below it, the cursor on the copy', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final goods = form.table('goods');
    // A cell typed and committed, then F9 on it.
    await goods.typeInto(0, 'Кількість', '3');
    await goods.select(0, 'Кількість');
    final recalcs = rpc.count('doc.recalculate');
    await goods.copyRow();

    expect(form.tableTab('goods').text, 'Товари (2)');
    expect(goods.rowTexts(1), goods.rowTexts(0));
    expect(goods.cell(1, 'Номенклатура').text, 'Стілець офісний');
    expect(goods.cell(1, 'Кількість').text, '3,000');
    expect(goods.currentCell, (1, goods.columnIndex('Кількість')));
    expect(goods.hasFocus, isTrue);
    expect(rpc.count('doc.recalculate'), greaterThan(recalcs));
    // 2 × 3 × 600,00 = 3 600,00; ПДВ 20 % = 720,00; total 4 320,00.
    expect(form.total('total'), '4 320,00');

    await form.save();
    final saved = _savedGoods(rpc);
    expect(saved, hasLength(2));
    expect(saved[1]['item'], itemChairId);
    expect(saved[1]['qty'], saved[0]['qty']);
    expect(saved[1]['price'], saved[0]['price']);
  });

  testWidgets('F9 after Esc of a cell edit copies the row', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    final goods = form.table('goods');
    await goods.select(0, 'Ціна');
    await goods.edit();
    expect(goods.editor, isShown);
    await goods.cancelEdit();
    expect(goods.isEditing, isFalse);
    await goods.copyRow();
    expect(form.tableTab('goods').text, 'Товари (2)');
    expect(goods.currentCell, (1, goods.columnIndex('Ціна')));
  });

  testWidgets('F9 while a cell is typed copies nothing', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    final goods = form.table('goods');
    await goods.select(0, 'Кількість');
    await goods.edit();
    await goods.copyRow();
    expect(form.tableTab('goods').text, 'Товари (1)');
    expect(goods.editor, isShown);
  });

  testWidgets('«Скопіювати рядок (F9)» of the toolbar copies the row', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    expect(form.copyRowButton.tooltip, 'Скопіювати рядок (F9)');
    await form.copyRowButton.tap();
    expect(form.tableTab('goods').text, 'Товари (2)');
  });
}
