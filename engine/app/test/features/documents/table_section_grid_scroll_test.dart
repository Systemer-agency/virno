// Tests that in a table part wider than the window (1280×700) the grid also
// scrolls sideways, so that the cell under the cursor is shown whole, going
// right and going back left. Scrolling only rows into view would leave the
// column after «Ціна», where Enter puts the cursor, shown only in part.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

/// A sales invoice whose goods table has many editable columns after «Ціна»,
/// together wider than the window.
FakeRpc _rpc() {
  final meta = deepCopyMap(salesInvoiceMeta);
  final goods = asJsonMap(asJsonList(meta['tables']).first);
  final fields = asJsonList(goods['fields']);
  final price = fields.indexWhere((f) => asJsonMap(f)['name'] == 'price');
  goods['fields'] = [
    ...fields.take(price + 1),
    for (var i = 0; i < 10; i++)
      {'name': 'extra$i', 'label': 'Колонка $i', 'kind': 'AMOUNT'},
    ...fields.skip(price + 1),
  ];
  return standardRpc()
    ..onValue('meta.documentTypes', [meta, ...documentTypes.skip(1)])
    ..onValue('doc.get', invoiceJson());
}

/// Checks that the current cell of [grid] lies wholly within the box of the
/// grid.
void _expectCurrentCellShown(TableSectionGridHarness grid, String step) {
  final (row, _) = grid.currentCell;
  final cell = grid.cell(row, grid.currentColumn).rect;
  final box = grid.rect;
  expect(
    cell.left >= box.left - 0.5 && cell.right <= box.right + 0.5,
    isTrue,
    reason:
        '$step: клітинка «${grid.currentColumn}» $cell має бути видна '
        'цілком у таблиці $box',
  );
}

void main() {
  testWidgets('the cell under the cursor scrolls into view whole', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final grid = app.documentForm.table('goods');
    expect(
      grid.cell(0, 'Колонка 9').rect.right,
      greaterThan(grid.rect.right),
      reason: 'the columns are wider than the window',
    );

    await grid.select(0, 'Ціна');
    await grid.typeCell('100');
    expect(grid.currentColumn, 'Колонка 0', reason: 'Enter moves on');
    _expectCurrentCellShown(grid, 'Enter після «Ціна»');

    for (var i = 0; i < 9; i++) {
      await grid.typeCell('${i + 1}');
      _expectCurrentCellShown(grid, 'Enter №${i + 2}');
    }
    expect(grid.currentColumn, 'Колонка 9');

    await grid.keys.end();
    _expectCurrentCellShown(grid, 'End');

    await grid.keys.home();
    expect(grid.currentColumn, grid.columns.first);
    _expectCurrentCellShown(grid, 'Home');

    await grid.keys.end();
    for (var i = 0; i < grid.columns.length - 1; i++) {
      await grid.keys.arrowLeft();
      _expectCurrentCellShown(grid, '← №${i + 1}');
    }
  }, skip: tableLayoutOnly);
  testWidgets('the list under a reference cell leaves the columns where they '
      'are: the cell and «№» do not slide aside when its row comes under '
      'the cursor (the list scrolls its own rows only)', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final grid = app.documentForm.table('goods');
    await grid.select(0, 'Кількість');
    await grid.keys.home();
    final first = grid.columns.first;
    final left = grid.cell(0, first).rect.left;
    expect(left, greaterThan(grid.rect.left), reason: '«№» before it');

    // A filled cell: the list with its value under the cursor.
    await grid.keys.edit();
    await app.screen.awaitRefSuggest();
    expect(grid.isSuggesting, isTrue);
    expect(grid.suggest.cursor, greaterThanOrEqualTo(0));
    await tester.pumpAndSettle();
    expect(grid.cell(0, first).rect.left, left);

    // typing: the first match under the cursor
    await grid.keys.escape();
    await grid.keys.escape();
    await grid.typeLikeBrowser('с');
    await app.screen.awaitRefSuggest();
    await tester.pumpAndSettle();
    expect(grid.cell(0, first).rect.left, left);
  }, skip: tableLayoutOnly);
}
