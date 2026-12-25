// Tests copying a table part as in a spreadsheet: the cell under the cursor, a
// Shift+arrow range, the rows of «№», Ctrl+A, the right-click menu; a reference
// is copied by its name, an amount without thousands separators. A cell being
// edited keeps its own keys.
//
// The tests are generic: they use the made-up type of the proof tests
// (`tasting_act`).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_grid/form_body.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';
import 'package:oblik/shell/routes.dart';

import '../../core/ui/form_grid/form_grid_harness.dart';
import '../../core/ui/table_selection/table_selection_harness.dart';
import '../../harness_core/harness.dart';
import '../../proof/proof_fixtures.dart';
import '../../support/test_app.dart';

void main() {
  Future<TestApp> open(WidgetTester tester) => pumpApp(
    tester,
    proofRpc(),
    location: AppRoutes.document(actId),
    window: const Size(1440, 900),
  );

  testWidgets('Ctrl+C copies the cell under the cursor: a reference by its '
      'name, an amount without the separators of thousands', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    await marks.select(2, 'Сорт');
    await marks.keys.copyCells();
    expect(clipboard.last, 'Рислінг');
    await app.documentForm.showTable('costs');
    final costs = app.documentForm.table('costs');
    await costs.select(1, 'Сума');
    await costs.keys.copyCellsIns();
    expect(clipboard.last, '1040,00');
  });

  testWidgets('Shift+arrows select a range from the cursor, which stays; '
      'Ctrl+Shift+C copies it with the headers', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    await marks.select(0, 'Сорт');
    await marks.keys.shift(LogicalKeyboardKey.arrowDown);
    await marks.keys.shift(LogicalKeyboardKey.end);
    expect(marks.currentColumn, 'Сорт *'); // the label of the screen
    expect(marks.cellInRange(1, 'Бал'), isTrue);
    expect(marks.cellInRange(2, 'Бал'), isFalse);
    await marks.keys.copyWithHeaders();
    expect(clipboard.cells, [
      // The name of a required column, without the form's « *».
      ['Сорт', 'Критерій', 'Бал'],
      ['Мерло', 'Аромат', '8'],
      ['Мерло', 'Смак', '9'],
    ]);
    await marks.keys.arrowDown();
    expect(marks.cellInRange(1, 'Бал'), isFalse);
  });

  testWidgets('a row moved, copied or deleted: the range of other rows at '
      'its place is gone', (tester) async {
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    Future<void> selectTwoRows() async {
      await marks.select(0, 'Критерій');
      await marks.keys.shift(LogicalKeyboardKey.arrowDown);
      expect(marks.cellInRange(1, 'Критерій'), isTrue);
    }

    await selectTwoRows();
    await marks.moveRowDown();
    expect(marks.cellInRange(0, 'Критерій'), isFalse, reason: 'moved');
    await selectTwoRows();
    await marks.copyRow();
    expect(marks.cellInRange(0, 'Критерій'), isFalse, reason: 'copied');
    await selectTwoRows();
    await marks.keys.deleteRow();
    expect(marks.cellInRange(0, 'Критерій'), isFalse, reason: 'deleted');
  });

  testWidgets('a click of «№» selects the row, Shift+click — the rows to '
      'it; Ctrl+A — the whole table', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    await marks.rowNumber(1).click();
    await marks.rowNumber(2).shiftClick();
    await marks.keys.copyCells();
    expect(clipboard.cells, [
      ['Мерло', 'Смак', '9'],
      ['Рислінг', 'Аромат', '7'],
    ]);
    await marks.keys.selectAll();
    await marks.keys.copyCells();
    expect(clipboard.cells.length, 3);
  });

  testWidgets('the mouse: Shift+click and a drag select the cells', (
    tester,
  ) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    await marks.cell(0, 'Критерій').click();
    await marks.cell(2, 'Бал').shiftClick();
    expect(marks.currentColumn, 'Критерій');
    await marks.keys.copyCells();
    expect(clipboard.cells, [
      ['Аромат', '8'],
      ['Смак', '9'],
      ['Аромат', '7'],
    ]);
    await marks.cell(1, 'Сорт').dragWithMouseTo(marks.cell(2, 'Критерій'));
    expect(marks.cellInRange(2, 'Критерій'), isTrue);
    await marks.keys.copyCells();
    expect(clipboard.cells, [
      ['Мерло', 'Смак'],
      ['Рислінг', 'Аромат'],
    ]);
  });

  testWidgets('the right button: the menu of a cell at the press', (
    tester,
  ) async {
    final app = await open(tester);
    await app.documentForm.showTable('costs');
    final costs = app.documentForm.table('costs');
    final menu = MenuHarness(tester);
    late bool atPress;
    await costs.cell(0, 'Стаття').rightPress(() async => atPress = menu.isOpen);
    expect(atPress, isTrue);
    expect(menu.isOpen, isTrue);
  });

  testWidgets('the right button: «Копіювати рядок» copies the row', (
    tester,
  ) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    await app.documentForm.showTable('costs');
    final costs = app.documentForm.table('costs');
    await costs.cell(0, 'Стаття').rightClick();
    final menu = MenuHarness(tester);
    expect(menu.labels, [
      'Копіювати в буфер Ctrl+C', // the keys under the label
      'Копіювати з заголовками Ctrl+Shift+C',
      'Копіювати рядок',
      'Копіювати таблицю Ctrl+A, Ctrl+Shift+C',
    ]);
    await menu.choose(const Key(TableCopyIds.copyRow));
    expect(clipboard.cells, [
      ['Келихи', '400,00'],
    ]);
  });

  testWidgets('an edited cell keeps its keys: Ctrl+A and Ctrl+C are the '
      'text field\'s', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    await app.documentForm.showTable('costs');
    final costs = app.documentForm.table('costs');
    await costs.select(0, 'Стаття');
    await costs.edit();
    expect(costs.isEditing, isTrue);
    await costs.keys.selectAll();
    await costs.keys.shift(LogicalKeyboardKey.arrowLeft);
    await costs.keys.copyCells();
    expect(costs.isEditing, isTrue);
    expect(costs.cellInRange(0, 'Сума'), isFalse);
    expect(clipboard.texts.where((t) => t.contains('\t')), isEmpty);
    // In a cell being edited, Shift+↑ ↓ act as the ↑ ↓ of the edit: the value
    // is kept, the cursor goes to the next row and no range starts.
    final (row, col) = costs.currentCell;
    await costs.keys.shift(LogicalKeyboardKey.arrowDown);
    expect(costs.isEditing, isFalse);
    expect(costs.currentCell, (row + 1, col));
    expect(costs.cellInRange(row, 'Стаття'), isFalse);
    expect(costs.cellInRange(row + 1, 'Стаття'), isFalse);
  });
  // On a Mac the text field of a cell being edited keeps ⌘A and ⌘C (and Ctrl+A,
  // which goes to the start of its line there), and the grid copies nothing.
  testWidgets('on a Mac an edited cell keeps ⌘A and ⌘C; out of the edit ⌘C '
      'copies the cell', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    await app.documentForm.showTable('costs');
    final costs = app.documentForm.table('costs');
    await costs.select(0, 'Стаття');
    await costs.keys.copyCells();
    expect(clipboard.texts, hasLength(1));
    await costs.edit();
    expect(costs.isEditing, isTrue);
    await costs.keys.selectAll();
    await costs.keys.ctrl(LogicalKeyboardKey.keyA);
    await costs.keys.copyCells();
    expect(costs.isEditing, isTrue);
    expect(costs.cellInRange(0, 'Сума'), isFalse);
    expect(clipboard.texts.where((t) => t.contains('\t')), isEmpty);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  const marksTable = [
    ['Сорт', 'Критерій', 'Бал'],
    ['Мерло', 'Аромат', '8'],
    ['Мерло', 'Смак', '9'],
    ['Рислінг', 'Аромат', '7'],
  ];

  testWidgets('«Копіювати таблицю» of the menu: every row with the headers; '
      'the range stays', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    await marks.select(0, 'Критерій');
    await marks.keys.shift(LogicalKeyboardKey.arrowDown);
    await marks.cell(1, 'Критерій').rightClick();
    await MenuHarness(tester).choose(const Key(TableCopyIds.copyTable));
    expect(clipboard.cells, marksTable);
    expect(ScreenHarness(tester).snack.message, 'Скопійовано 3 рядки');
    expect(marks.cellInRange(1, 'Критерій'), isTrue);
    expect(marks.cellInRange(0, 'Критерій'), isTrue);
  });

  testWidgets('a finger: a long press of a cell opens the same menu without '
      'keys; no editor, no range', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await pumpApp(
      tester,
      proofRpc(),
      location: AppRoutes.document(actId),
      window: WindowSize.tabletLandscape,
    );
    final marks = app.documentForm.table('marks');
    await marks.cell(2, 'Бал').touchAndHold();
    expect(marks.isEditing, isFalse);
    expect(marks.currentCell, (2, 2));
    expect(marks.cellInRange(2, 'Бал'), isFalse);
    final menu = MenuHarness(tester);
    expect(menu.labels, [
      'Копіювати в буфер',
      'Копіювати з заголовками',
      'Копіювати рядок',
      'Копіювати таблицю',
    ]);
    await menu.choose(const Key(TableCopyIds.copyRow));
    expect(clipboard.cells, [
      ['Рислінг', 'Аромат', '7'],
    ]);
    expect(ScreenHarness(tester).snack.message, 'Скопійовано 1 рядок');
    // Holding «№» opens the same menu.
    await marks.rowNumber(0).touchAndHold();
    await MenuHarness(tester).choose(const Key(TableCopyIds.copyTable));
    expect(clipboard.cells, marksTable);
  });

  testWidgets('a finger: a long press of the edited cell is its text '
      'field\'s, a finger that scrolls opens no menu', (tester) async {
    final app = await pumpApp(
      tester,
      proofRpc(),
      location: AppRoutes.document(actId),
      window: WindowSize.tabletLandscape,
    );
    final marks = app.documentForm.table('marks');
    // A finger that moves further than a press: a scroll, no menu, no edit.
    await marks.cell(1, 'Бал').touchAndDrag(const Offset(0, -60));
    expect(MenuHarness(tester).isOpen, isFalse);
    expect(marks.isEditing, isFalse);
    // The edited cell: its long press selects a word of the field.
    await marks.cell(1, 'Бал').touch();
    expect(marks.isEditing, isTrue);
    await marks.cell(1, 'Бал').touchAndHold();
    expect(MenuHarness(tester).isOpen, isFalse);
    expect(marks.isEditing, isTrue);
  });

  testWidgets('a finger on a card: the menu of the row; the card neither '
      'expands nor folds', (tester) async {
    GridLayoutChoice.debugForced = GridLayout.cards;
    addTearDown(() => GridLayoutChoice.debugForced = null);
    final clipboard = CopiedText(tester);
    final app = await pumpApp(
      tester,
      proofRpc(),
      location: AppRoutes.document(actId),
      window: WindowSize.phone,
    );
    // On a phone the table lies in the scroll of the form, under the fields.
    await app.documentForm
        .first(FormBodyHarness.kind)
        .scrollToBox(FormBody.restKey);
    final marks = app.documentForm.table('marks');
    expect(marks.showsCards, isTrue);
    final expanded = marks.expandedRow;
    await marks.bringIntoView(1, marks.card(1).root);
    await marks.card(1).touchAndHold();
    expect(marks.expandedRow, expanded);
    final menu = MenuHarness(tester);
    expect(menu.labels.last, 'Копіювати таблицю');
    // A card has no cell under a cursor: «Копіювати з заголовками» copies its
    // row.
    await menu.choose(const Key(TableCopyIds.copyWithHeaders));
    expect(clipboard.cells, [
      ['Сорт', 'Критерій', 'Бал'],
      ['Мерло', 'Смак', '9'],
    ]);
    await marks.bringIntoView(2, marks.card(2).root);
    await marks.card(2).touchAndHold();
    await MenuHarness(tester).choose(const Key(TableCopyIds.copyTable));
    expect(clipboard.cells, marksTable);
    expect(marks.expandedRow, expanded);
  });
  testWidgets('the mouse held long on a card is a click: the card expands, '
      'no menu', (tester) async {
    GridLayoutChoice.debugForced = GridLayout.cards;
    addTearDown(() => GridLayoutChoice.debugForced = null);
    final app = await open(tester);
    final marks = app.documentForm.table('marks');
    expect(marks.showsCards, isTrue);
    await marks.bringIntoView(1, marks.card(1).root);
    await marks.card(1).clickAndHold();
    expect(MenuHarness(tester).isOpen, isFalse);
    expect(marks.expandedRow, 1);
  });

  testWidgets('the mouse held long on a cell is a click: the cell becomes '
      'current, no menu, no editor', (tester) async {
    final table = (await open(tester)).documentForm.table('marks');
    await table.cell(2, 'Бал').clickAndHold();
    expect(MenuHarness(tester).isOpen, isFalse);
    expect(table.currentCell, (2, 2));
    expect(table.isEditing, isFalse);
  });
}
