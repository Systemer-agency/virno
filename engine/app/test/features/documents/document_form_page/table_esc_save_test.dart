// Tests that a cell typed and committed with Enter, then Esc, then Ctrl+S at
// once does not leave the document unsaved. Enter leaves the cell, so Esc
// belongs to the form: «Закрити документ?». Ctrl+S there saves (from anywhere
// in the form) instead of being lost.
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

void main() {
  testWidgets('Enter in the last cell, Esc, Ctrl+S saves the document', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final goods = form.table('goods');
    // «Ціна» is the last cell the user types in the row.
    await goods.typeInto(0, 'Ціна', '700');
    expect(goods.isEditing, isFalse);
    expect(form.isDirty, isTrue);

    await goods.cancelEdit(); // Esc
    expect(form.leaveDialog, isShown);
    await form.save(); // Ctrl+S

    expect(rpc.count('doc.save'), 1);
    final doc = asJsonMap(rpc.lastParams('doc.save')['doc']);
    final row = asJsonMap(asJsonList(asJsonMap(doc['tables'])['goods']).single);
    expect(row['price'], '700.0000');
    expect(form.leaveDialog, isNotShown);
    expect(app.screen, showsText('Документ записано'));
  });

  testWidgets('Esc in a cell being typed cancels the edit, Ctrl+S saves', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final goods = form.table('goods');
    await goods.typeInto(0, 'Кількість', '3');
    await goods.select(0, 'Ціна');
    await goods.edit();
    expect(goods.editor, isShown);
    await goods.cancelEdit(); // Esc: the edit only
    expect(goods.isEditing, isFalse);
    expect(form.leaveDialog, isNotShown);
    expect(goods.hasFocus, isTrue);
    await form.save();
    expect(rpc.count('doc.save'), 1);
    expect(form.isDirty, isFalse);
  });
}
