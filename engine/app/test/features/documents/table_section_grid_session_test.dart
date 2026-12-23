// Tests keyboard sessions in a tabular section: rows filled the way an
// accountant does it (Ins, a letter opens the list under the cell, Enter takes
// the item, then quantity ⏎ price ⏎), many times in a row. The typed digits
// must land in the cell that the cursor shows, and the grid must keep taking
// keys however long the session is.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()..onValue('doc.get', invoiceJson());

/// Types one row: Ins, «с» opens the list under «Номенклатура», ↓ [down] times,
/// Enter takes the item; then quantity ⏎ price ⏎.
///
/// A digit goes the way a browser delivers it: the key event goes through the
/// focus tree, and when a cell editor is open, the character then reaches the
/// text field through the text input connection.
Future<void> _fillRow(
  TableSectionGridHarness grid, {
  required int down,
  required String qty,
  required String price,
}) async {
  await grid.insertRow();
  await grid.pressChar('с');
  expect(grid.suggest, isShown);
  expect(grid.screen.picker, isNotShown);
  for (var i = 0; i < down; i++) {
    await grid.keys.arrowDown();
  }
  await grid.keys.enter();
  expect(grid.isSuggesting, isFalse);
  await grid.typeLikeBrowser(qty);
  await grid.keys.enter();
  await grid.typeLikeBrowser(price);
  await grid.keys.enter();
}

void main() {
  testWidgets(
    'list → quantity → price, 12 rows in a row: every value in its cell',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      final grid = app.documentForm.table('goods');
      expect(grid.cell(0, 'Кількість').text, '2,000');
      await grid.select(0, 'Кількість');

      final expected = <(String, String, String)>[];
      for (var i = 0; i < 12; i++) {
        final qty = '${i + 1}';
        final price = '${10 + i}5';
        await _fillRow(grid, down: i.isOdd ? 1 : 0, qty: qty, price: price);
        expected.add((
          i.isOdd ? itemTableId : itemChairId,
          '$qty.000',
          '$price.0000',
        ));
        final rows = grid.rowData;
        expect(rows.length, i + 2, reason: 'row ${i + 1} added');
        final row = rows[i + 1];
        expect(
          (row['item'], row['qty'], row['price']),
          expected.last,
          reason: 'row ${i + 1}',
        );
        // The cursor stays on the price of the filled row, and no edit is open.
        expect(grid.currentCell, (i + 1, 2), reason: 'row ${i + 1}');
        expect(grid.isEditing, isFalse);
      }
      final rows = grid.rowData;
      for (var i = 0; i < expected.length; i++) {
        final row = rows[i + 1];
        expect((row['item'], row['qty'], row['price']), expected[i]);
      }
    },
  );

  testWidgets(
    'fast typing right after the list closes: the digits go to quantity',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      final grid = app.documentForm.table('goods');
      expect(grid.cell(0, 'Кількість').text, '2,000');
      await grid.select(0, 'Кількість');
      for (var i = 0; i < 8; i++) {
        await grid.insertRow();
        await grid.pressChar('с');
        // Enter in the list and the digits without a frame between them:
        // the recalc is not answered yet.
        await grid.keys.send(LogicalKeyboardKey.enter);
        await grid.sendChar('7');
        await grid.keys.send(LogicalKeyboardKey.enter);
        await grid.sendChar('3');
        await grid.keys.send(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        final row = grid.rowData[i + 1];
        expect(
          (row['item'], row['qty'], row['price']),
          (itemChairId, '7.000', '3.0000'),
          reason: 'row ${i + 1}',
        );
      }
    },
  );
  testWidgets(
    'a cell error cleared while the cell is typed keeps the editor and digits',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpcWithQtyError(),
        location: '/documents/$invoiceId',
      );
      final form = app.documentForm;
      await form.postButton.tap();
      expect(app.screen, showsTooltip('Недостатньо залишку'));
      final grid = form.table('goods');
      expect(grid.cellError(0, 'Кількість'), 'Недостатньо залишку');

      // Another item in row 1: the picker, Enter, the cursor on quantity.
      expect(grid.cell(0, 'Номенклатура').text, 'Стілець офісний');
      await grid.select(0, 'Номенклатура');
      await grid.keys.enter();
      await grid.keys.arrowDown();
      await grid.keys.send(LogicalKeyboardKey.enter);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 20));
      expect(grid.currentCell, (0, 1));

      // «7» before the recalc answers, «5» after it cleared the error.
      await grid.typeLikeBrowser('7');
      expect(grid.editor, isShown);
      await tester.pump(const Duration(milliseconds: 300));
      expect(app.screen, hidesTooltip('Недостатньо залишку'));
      await grid.typeLikeBrowser('5');
      expect(grid.editor, isShown);
      expect(grid.editorText, '75');
      await grid.keys.send(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      final row = grid.rowData[0];
      expect((row['item'], row['qty']), (itemTableId, '75.000'));
      expect(grid.currentCell, (0, 2));
    },
  );
}

/// A failed posting marks the quantity cell (a tooltip with the message); the
/// recalculation of the next edit clears the mark while the quantity is being
/// typed.
FakeRpc _rpcWithQtyError() {
  final rpc = _rpc()
    ..onError(
      'doc.save',
      const RpcException(
        code: RpcErrorCode.validation,
        message: 'Документ не може бути проведений',
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {'field': 'goods[0].qty', 'message': 'Недостатньо залишку'},
          ],
        },
      ),
    );
  // The server answers a recalc a little later, as over the network.
  rpc.on(
    'doc.recalculate',
    (p) => Future.delayed(
      const Duration(milliseconds: 200),
      () => recalcInvoice(asJsonMap(p['doc'])),
    ),
  );
  return rpc;
}
