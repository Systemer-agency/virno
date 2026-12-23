// Tests typing in a cell of a tabular section. If the key events of the text
// field bubbled up to the grid, only the last digit would be kept («125» →
// «5»), and Delete during editing would remove the whole row.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()..onValue('doc.get', invoiceJson());

/// The goods grid of the opened invoice with the quantity of the first row
/// selected (a click).
Future<TableSectionGridHarness> _quantity(TestApp app) async {
  final grid = app.documentForm.table('goods');
  expect(grid.cell(0, 'Кількість').text, '2,000');
  await grid.select(0, 'Кількість');
  return grid;
}

/// Presses the keys of [text] the way a browser delivers them: the key event
/// goes through the focus tree first; when a cell editor is open, the
/// character then reaches the text field through the text input connection.
Future<void> _typeAll(TableSectionGridHarness grid, String text) =>
    grid.typeLikeBrowser(text, withCharacter: false);

String _sentQty(FakeRpc rpc) {
  final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
  final row = asJsonMap(asJsonList(asJsonMap(sent['tables'])['goods']).single);
  return row['qty'].toString();
}

/// Web and desktop select all the text of a field when it gets the focus
/// (`EditableText.selectAllOnFocus`); the test platform (Android) does not. The
/// typing tests run on both kinds.
final _platforms = TargetPlatformVariant({
  TargetPlatform.android,
  TargetPlatform.linux,
  TargetPlatform.windows,
});

void main() {
  testWidgets(
    'typing «125» into a quantity cell keeps every digit',
    variant: _platforms,
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);

      await _typeAll(grid, '125');
      expect(grid.editorText, '125');

      await grid.keys.enter();
      expect(_sentQty(rpc), '125.000');
      expect(grid.cell(0, 'Кількість').text, '125,000');
    },
  );

  testWidgets(
    'F2 then typing replaces the selected value with all digits',
    variant: _platforms,
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);
      await grid.edit();
      expect(grid.editor, isShown);

      await _typeAll(grid, '120');
      expect(grid.editorText, '120');
      await grid.keys.enter();
      expect(_sentQty(rpc), '120.000');
    },
  );

  testWidgets(
    'Delete and ← while editing act on the text, not on the row or the cell',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);
      final column = grid.currentCell.$2;

      await _typeAll(grid, '125');
      // ← moves the text cursor before «5»; the current cell stays.
      await grid.keys.send(LogicalKeyboardKey.arrowLeft);
      await tester.pump();
      expect(grid.editor, isShown);
      expect(grid.currentCell.$2, column);
      expect(grid.editorValue.selection.baseOffset, 2);

      // Delete removes «5», the row is still there.
      await grid.keys.send(LogicalKeyboardKey.delete);
      await tester.pump();
      expect(grid.editor, isShown);
      expect(grid.editorText, '12');
      expect(app.documentForm.tableTab('goods').text, 'Товари (1)');

      // Home / End also stay inside the text.
      await grid.keys.send(LogicalKeyboardKey.home);
      await tester.pump();
      expect(grid.currentCell.$2, column);
      expect(grid.editor, isShown);

      await grid.keys.enter();
      expect(_sentQty(rpc), '12.000');
      expect(app.documentForm.tableTab('goods').text, 'Товари (1)');
    },
  );

  testWidgets(
    'fast «35⏎» within one frame keeps the digits and commits',
    variant: _platforms,
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);
      // No frame between the keys: the editor has not taken the focus yet.
      await grid.keys.send(LogicalKeyboardKey.digit3);
      await grid.keys.send(LogicalKeyboardKey.digit5);
      await grid.keys.send(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(grid.editor, isNotShown);
      expect(_sentQty(rpc), '35.000');
    },
  );

  testWidgets('without an open editor Delete still removes the row', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final grid = await _quantity(app);
    expect(grid.editor, isNotShown);
    await grid.deleteRow();
    expect(app.documentForm.tableTab('goods').text, 'Товари (0)');
  });

  testWidgets(
    'typing «58.29» into a text cell without F2 keeps it',
    variant: _platforms,
    (tester) async {
      // A text column like «Код УКТ ЗЕД / ДКПП» of a tax invoice.
      final meta = deepCopyMap(salesInvoiceMeta);
      final goods = asJsonMap(asJsonList(meta['tables']).first);
      asJsonList(goods['fields']).add({
        'name': 'uktzed',
        'label': 'Код УКТ ЗЕД / ДКПП',
        'kind': 'STRING',
      });
      final rpc = _rpc()
        ..onValue('meta.documentTypes', [meta, ...documentTypes.skip(1)]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = app.documentForm.table('goods');
      await grid.select(0, 'Код УКТ ЗЕД / ДКПП');

      await _typeAll(grid, '58.29');
      expect(grid.editorText, '58.29');
      await grid.keys.enter();
      expect(grid.cell(0, 'Код УКТ ЗЕД / ДКПП').text, '58.29');
      final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
      final row = asJsonMap(
        asJsonList(asJsonMap(sent['tables'])['goods']).single,
      );
      expect(row['uktzed'], '58.29');
    },
  );

  group('a scanner right after Enter (web, «⏎4567» gave «4»)', () {
    setUp(() {
      // The browser's text input is not the editor's yet.
      refKeepsTypedKeys = true;
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() {
        refKeepsTypedKeys = kIsWeb;
        browserTextFieldHasFocus = hasFocus;
      });
    });

    testWidgets('a number cell: every digit is in the editor, in place of '
        'the old value', (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);
      await grid.keys.keyThenType(LogicalKeyboardKey.enter, '4567');
      expect(grid.editorText, '4567');
      await grid.keys.enter();
      expect(_sentQty(rpc), '4567.000');
    });

    testWidgets('a number cell: the browser\'s input is the editor\'s by the '
        'time the held digits come — they are typed all the same', (
      tester,
    ) async {
      // The key door holds what is typed right after Enter for a page that it
      // may open. None opens, and by then the editor of the cell has the
      // keyboard and the browser's input. The browser never types the held
      // keys, because the client kept them.
      browserTextFieldHasFocus = () => true;
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);
      await grid.keys.keyThenType(LogicalKeyboardKey.enter, '4567');
      expect(grid.editorText, '4567');
    });

    testWidgets('a number cell: the scanner\'s Enter at the end commits the '
        'whole number', (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);
      await grid.keys.keyThenType(LogicalKeyboardKey.enter, '4567');
      await grid.keys.send(LogicalKeyboardKey.enter);
      await grid.settle();
      expect(_sentQty(rpc), '4567.000');
    });

    testWidgets(
      '«⏎4567⏎» of a scanner within one frame: the number is written and the keyboard moves on as after the Enter of a person',
      (tester) async {
        final rpc = _rpc();
        final app = await pumpApp(
          tester,
          rpc,
          location: '/documents/$invoiceId',
        );
        final grid = await _quantity(app);
        // Typing as a user does: Enter, the digits, Enter, one frame each.
        await grid.keys.enter();
        await grid.keys.typeKeys('12');
        await grid.keys.enter();
        expect(_sentQty(rpc), '12.000');
        expect(grid.isEditing, isFalse);
        final moved = grid.currentCell;
        expect(moved, isNot((0, grid.columns.indexOf('Кількість'))));
        // A scanner on the same cell types all of it before the next frame.
        await grid.select(0, 'Кількість');
        await grid.keys.send(LogicalKeyboardKey.enter);
        await grid.keys.typeKeys('4567', settle: false);
        await grid.keys.send(LogicalKeyboardKey.enter);
        await grid.settle();
        expect(_sentQty(rpc), '4567.000');
        expect(grid.isEditing, isFalse);
        expect(grid.currentCell, moved);
      },
    );

    testWidgets('a cell being typed, Enter and the next value before a frame '
        '(a slow computer): the next cell has every digit and the input of '
        'the page — Backspace works in it', (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = await _quantity(app);
      await grid.keys.typeKeys('5');
      expect(grid.editorText, '5');
      final left = grid.currentCell;
      await grid.keys.keyThenType(LogicalKeyboardKey.enter, '3721');
      expect(_sentQty(rpc), '5.000');
      expect(grid.currentCell, isNot(left));
      expect(grid.isEditing, isTrue);
      expect(grid.editorText, '3721');
      expect(grid.editor.hasFocus, isTrue);
      expect(grid.editorHasInput, isTrue);
      await grid.editor.enterText('372');
      expect(grid.editorText, '372');
    });

    testWidgets('a reference cell: every letter is in the search of the list '
        'under it', (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final grid = app.documentForm.table('goods');
      await grid.select(0, 'Номенклатура');
      await grid.keys.keyThenType(LogicalKeyboardKey.enter, 'стіл');
      await app.screen.awaitRefSuggest();
      expect(grid.editorText, 'стіл');
      expect(rpc.lastParams('catalog.list')['search'], 'стіл');
    });
  });
}
