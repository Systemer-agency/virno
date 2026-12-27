// Drives `MatrixGrid`, a table part that its model (`TableMeta.shape`) shows as
// a matrix. Rows and columns are addressed by the values of `rowsBy` / `colsBy`
// (an id, an ISO date) or by position; the cell shows its text; typing arrives
// as the keyboard delivers it (the first character starts the editor in the
// line above the grid).
import 'package:flutter/gestures.dart' show kDoubleTapTimeout;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/matrix_grid/matrix_grid.dart';

import '../../../harness_core/harness.dart';
import '../table_selection/table_selection_harness.dart';

export 'matrix_cell_dialog/matrix_cell_dialog_harness.dart';

class MatrixGridHarness extends Harness {
  MatrixGridHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MatrixGridHarness>(
    'матриця',
    _isGrid,
    MatrixGridHarness.new,
  );

  static bool _isGrid(Widget w) => w is MatrixGrid;

  static const _inputKey = Key('matrix-cell-input');

  MatrixGridState get _state => stateAs<MatrixGridState>();

  /// The row labels in display order.
  List<String> get rowLabels => [for (final r in _state.rowKeys) r.label];

  /// The rows' `rowsBy` values in display order.
  List<String> get rowValues => [for (final r in _state.rowKeys) r.value];

  /// The column labels («1», «2» … for the days of a month).
  List<String> get columnLabels => [for (final c in _state.colKeys) c.label];

  /// The columns' `colsBy` values.
  List<String> get columnValues => [for (final c in _state.colKeys) c.value];

  /// The column headers on the screen: the label of the rows, the labels of
  /// the columns with their second lines, the totals.
  List<String> get headerTexts =>
      byKey(WidgetHarness.kind, const Key('matrix-header')).texts;

  /// The height of the column headers.
  double get headerHeight =>
      byKey(WidgetHarness.kind, const Key('matrix-header')).size.height;

  /// How many matrix columns are fully visible beside the frozen parts.
  int get columnsInSight => _state.columnsInSight;

  /// Whether the totals of a row scroll after the columns (a narrow
  /// window) instead of standing on the right.
  bool get totalsScroll => _state.totalsScroll;

  /// The current cell: (row, column) in the displayed order.
  (int, int) get cursor => (_state.row, _state.col);

  /// The `rowsBy` and `colsBy` values of the current cell.
  (String?, String?) get currentCell =>
      (_state.currentRow?.value, _state.currentCol?.value);

  bool get isEditing => _state.editing;

  /// The cell [row] × [col] (values of `rowsBy` / `colsBy`).
  WidgetHarness cell(String row, String col) =>
      byKey(WidgetHarness.kind, ValueKey('matrix-cell-$row-$col'));

  /// The text the cell [row] × [col] shows.
  String cellText(String row, String col) => cell(row, col).texts.join(' ');

  /// The error of cell [row] × [col] (its tooltip), `null` if none.
  String? cellError(String row, String col) =>
      byKey(GridCellHarness.anyKind, ValueKey('matrix-cell-$row-$col')).tooltip;

  /// Whether the cell [row] × [col] is marked as wrong: its frame has the
  /// colour of an error, as a cell of a table part with an error.
  bool cellMarked(String row, String col) {
    final c = cell(row, col);
    if (!c.exists) return false;
    final error = Theme.of(c.element).colorScheme.error;
    for (final e in descendantsOf(c.element)) {
      final w = e.widget;
      if (w
          case Container(decoration: BoxDecoration(border: final Border border))
          when border.top.color == error) {
        return true;
      }
    }
    return false;
  }

  /// «№» of the row [row] (value of `rowsBy`): a click selects the row
  /// whole for the copying.
  WidgetHarness rowNumber(String row) =>
      byKey(WidgetHarness.kind, ValueKey('matrix-number-$row'));

  /// Whether the cell [row] × [col] is in the selected range of the
  /// copying.
  bool cellInRange(String row, String col) =>
      cell(row, col).first(TableRangeMarkHarness.kind).isSelected;

  /// The row [row] (value of `rowsBy`): its number, label, cells, totals.
  WidgetHarness row(String row) =>
      byKey(WidgetHarness.kind, ValueKey('matrix-row-$row'));

  /// The texts of row [value] as shown, cells included.
  List<String> rowTexts(String value) => row(value).texts;

  /// The footer line, `[]` when there is none.
  List<String> get footerTexts {
    final f = byKey(WidgetHarness.kind, const Key('matrix-footer'));
    return f.exists ? f.texts : const [];
  }

  /// The line above the grid: the current cell and its fields.
  String get editLine =>
      byKey(WidgetHarness.kind, const Key('matrix-edit-line')).texts.join(' ');

  /// The error of the current cell in the line above the grid, `null` if
  /// none.
  String? get errorLine {
    final e = byKey(WidgetHarness.kind, const Key('matrix-cell-error'));
    return e.exists ? e.text : null;
  }

  /// The cell editor (while typing).
  TextFieldHarness get cellInput => byKey(TextFieldHarness.kind, _inputKey);

  /// Clicks the cell, moving the cursor there; the page with the semantics tree
  /// gets the click too ([Harness.pageTap]).
  Future<void> selectCell(String row, String col) async {
    final c = cell(row, col);
    if (!c.exists) {
      throw HarnessFailure('Не знайдено ${c.description}.${c.absentHint()}');
    }
    await c.pageTap();
  }

  /// What the form does after a failed save: the cursor and the focus to
  /// the cell of the row [row] of the table part (`MatrixGridState.focusCell`).
  Future<void> focusCell(int row, [String? field]) async {
    _state.focusCell(row, field);
    await settle();
  }

  /// A double click on the cell: Enter on it.
  Future<void> doubleTapCell(String row, String col) =>
      cell(row, col).doubleTap();

  /// A finger taps the cell: in touch mode one tap edits it, as a double click
  /// does with the mouse. The harness then lets the double-tap time pass (the
  /// mouse's double click is still there).
  Future<void> touchCell(String row, String col) async {
    await cell(row, col).touch();
    await tester.pump(kDoubleTapTimeout);
    await settle();
  }

  /// The on-screen keyboard the cell editor requests.
  TextInputType? get cellKeyboard =>
      cellInput.widgetAs<TextField>().keyboardType;

  /// Types [text] into the grid: the first character starts the editor,
  /// the rest goes into it; Enter saves (a frame after each step, as the
  /// keyboard does).
  Future<void> typeCell(String text) async {
    await keys.typeKeys(text[0], settle: false);
    await tester.pump();
    final input = keyed(_inputKey);
    if (input.evaluate().length != 1) {
      throw HarnessFailure(
        '$description: перший символ «${text[0]}» не відкрив редактор '
        'клітинки (matrix-cell-input).',
      );
    }
    await cellInput.enterText(text);
    await keys.send(LogicalKeyboardKey.enter);
    await settle();
  }

  /// [key] to the grid, then the frame settles (arrows, Delete, Esc, Ins).
  Future<void> pressInGrid(LogicalKeyboardKey key) => keys.press(key);

  /// Clicks the row header, which sorts the rows by their labels (ascending,
  /// descending, as given).
  Future<void> sortRows() =>
      byKey(WidgetHarness.kind, const Key('matrix-rows-header')).tap();

  /// Clicks the header of frozen column [index] (the columns of a row beside
  /// its name, then its totals), which sorts the rows by it.
  Future<void> sortBy(int index) =>
      byKey(WidgetHarness.kind, Key('matrix-sort-$index')).tap();

  /// Types [text] into the cell editor without saving it: the first character
  /// opens the editor, with the matching codes beside it ([suggestions]).
  Future<void> startTyping(String text) async {
    await keys.typeKeys(text[0], settle: false);
    await tester.pump();
    await cellInput.enterText(text);
    await tester.pump();
  }

  /// The codes that match what is typed, shown beside the editor; `''` if none.
  String get suggestions {
    final s = byKey(WidgetHarness.kind, const Key('matrix-cell-suggestions'));
    return s.exists ? s.texts.join(' ') : '';
  }

  /// The text style of cell [row] × [col] (the tone of its value; bold for a
  /// mark changed by hand).
  TextStyle? cellStyle(String row, String col) {
    for (final e in descendantsOf(cell(row, col).element)) {
      if (e.widget case Text(:final style)) return style;
    }
    return null;
  }

  /// Whether the column [col] (value of `colsBy`) is shaded: not a working
  /// one.
  bool columnMuted(String col) =>
      _state.colKeys.firstWhere((c) => c.value == col).muted;

  /// The hover text of the header of column [col].
  String? columnTooltip(String col) =>
      _state.colKeys.firstWhere((c) => c.value == col).tooltip;

  /// The footer line [label] (a numeric attribute of the columns: «Норма
  /// годин»), `[]` when there is none; the first line is [footerTexts].
  List<String> footerLine(String label) {
    final first = footerTexts;
    if (first.isNotEmpty && first.first == label) return first;
    final f = byKey(WidgetHarness.kind, Key('matrix-footer-$label'));
    return f.exists ? f.texts : const [];
  }

  /// Shift+Space: the row of the cursor whole, as a click of its «№».
  Future<void> selectCurrentRow() => keys.shift(LogicalKeyboardKey.space);

  /// The confirmation that Del on whole rows asks («Видалити рядок»).
  ConfirmDialogHarness get removeRowsQuestion =>
      screen.byKey(ConfirmDialogHarness.kind, const Key('matrix-remove-rows'));

  /// The cell editor (Enter / F2 on a cell with details).
  MatrixCellDialogHarness get cellDialog =>
      screen.first(MatrixCellDialogHarness.kind);
}
