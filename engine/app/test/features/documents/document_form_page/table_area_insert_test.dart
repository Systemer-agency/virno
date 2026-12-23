// Tests that Ins adds a row wherever the focus is in the form: in the grid, on
// the tab strip of the tables (also after a click on a tab), on a row button,
// in a table without rows, in a field of the header or «Коментар». While a cell
// is being edited, Ins adds nothing.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'table_area_harness.dart';

FakeRpc _rpc() => standardRpc()..onValue('doc.get', invoiceJson());

/// Puts the focus on the tab strip of the tables.
Future<void> _focusTabStrip(DocumentFormHarness form) async {
  await form.focusTableTabs();
  expect(form.tableTabs.hasFocus, isTrue);
}

void main() {
  testWidgets('Ins on the tab strip adds a row and puts the cursor in it', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    await _focusTabStrip(form);
    await form.keys.insertRow();
    expect(form.tableTab('goods').text, 'Товари (2)');
    expect(form.table().currentCell, (1, 0));
    // The keyboard is now in the grid, so F2 / typing go to the new row.
    expect(form.table().hasFocus, isTrue);
  });

  testWidgets('Ins in a table without rows (focus on its tab) adds the first '
      'row', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    await _focusTabStrip(form);
    await form.keys.arrowRight();
    expect(form, showsText('Рядків немає. Натисніть Ins, щоб додати рядок.'));
    await form.keys.insertRow();
    expect(form.tableTab('services').text, 'Послуги (1)');
    expect(form.table('services').currentCell, (0, 0));
  });

  testWidgets('Ins on the «Додати рядок» button adds one row', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    await form.addRowButton.focus();
    expect(form.addRowButton.hasFocus, isTrue);
    await form.keys.insertRow();
    expect(form.tableTab('goods').text, 'Товари (2)');
  });

  testWidgets('Ins while a cell is typed adds no row', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    final goods = form.table('goods');
    expect(goods.cell(0, 'Кількість').text, '2,000');
    await goods.select(0, 'Кількість');
    await goods.edit();
    expect(goods.editor, isShown);
    await goods.insertRow();
    expect(form.tableTab('goods').text, 'Товари (1)');
    expect(goods.editor, isShown);
  });

  testWidgets(
    'Ins in a field of the header adds a row to the table shown, the cursor in its first column',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      final form = app.documentForm;
      await form.field('counterparty').focus();
      await form.keys.insertRow();
      expect(form.tableTab('goods').text, 'Товари (2)');
      expect(form.table().currentCell, (1, 0));
      expect(form.table().hasFocus, isTrue);
    },
  );

  testWidgets('a click on a tab from a field: Ins adds the row to that tab', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    await form.field('counterparty').focus();
    await form.tableTab('services').tap();
    expect(form.tableTabs.hasFocus, isTrue);
    await form.keys.insertRow();
    expect(form.tableTab('services').text, 'Послуги (1)');
    expect(form.table('services').currentCell, (0, 0));
    expect(form.tableTab('goods').text, 'Товари (1)');
  });
}
