import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/columns_dialog/columns_dialog.dart';

import '../../../harness_core/harness.dart';

/// «Колонки» of a table (`ColumnsDialog`): the list of the columns, each
/// with its box «показувати», and the buttons «Вище», «Нижче», «Типові
/// налаштування», «Застосувати».
class ColumnsDialogHarness extends AppDialogHarness {
  ColumnsDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ColumnsDialogHarness>(
    'вікно «Колонки»',
    _isColumns,
    ColumnsDialogHarness.new,
  );

  static bool _isColumns(Widget w) => w is ColumnsDialog;

  ColumnsDialogState get _state {
    final e = element;
    if (e is StatefulElement && e.state is ColumnsDialogState) {
      return e.state as ColumnsDialogState;
    }
    throw HarnessFailure('$description: це не ColumnsDialog.');
  }

  /// The list of the columns.
  DenseTableHarness get list => first(DenseTableHarness.kind);

  /// The names of the columns in the current order of the list.
  List<String> get labels => [for (final c in _state.items) c.label];

  /// The names of the columns shown (their box checked), in order.
  List<String> get shownLabels => [
    for (final c in _state.items)
      if (c.shown) c.label,
  ];

  /// The name of the column under the list cursor.
  String get current => labels[list.selectedIndex];

  /// ↓ or ↑ [times] over the list.
  Future<void> down([int times = 1]) async {
    for (var i = 0; i < times; i++) {
      await press(LogicalKeyboardKey.arrowDown);
    }
  }

  Future<void> up([int times = 1]) async {
    for (var i = 0; i < times; i++) {
      await press(LogicalKeyboardKey.arrowUp);
    }
  }

  /// Пробіл: shows or hides the column under the cursor.
  Future<void> toggle() => press(LogicalKeyboardKey.space);

  /// Ctrl+↑ / Ctrl+↓: moves the column under the cursor.
  Future<void> moveUp() => ctrl(LogicalKeyboardKey.arrowUp);
  Future<void> moveDown() => ctrl(LogicalKeyboardKey.arrowDown);

  /// Alt+↓: the same as Ctrl+↓.
  Future<void> altMoveDown() => alt(LogicalKeyboardKey.arrowDown);

  /// Enter: applies the choice.
  Future<void> applyByKey() => press(LogicalKeyboardKey.enter);

  /// Esc: closes without a change.
  Future<void> escape() => press(LogicalKeyboardKey.escape);

  ButtonHarness get upButton => byKey(ButtonHarness.kind, ColumnsDialog.upKey);
  ButtonHarness get downButton =>
      byKey(ButtonHarness.kind, ColumnsDialog.downKey);
  ButtonHarness get defaultsButton =>
      byKey(ButtonHarness.kind, ColumnsDialog.defaultsKey);
  ButtonHarness get applyButton =>
      byKey(ButtonHarness.kind, ColumnsDialog.applyKey);

  /// Clicks the box of the column [label] with the mouse.
  Future<void> clickBox(String label) async {
    final p = labels.indexOf(label);
    if (p < 0) {
      throw HarnessFailure(
        '$description: немає колонки «$label». Є: ${shortList(labels)}.',
      );
    }
    // A low window shows only part of the list: scroll to the row first.
    final box = list.cell(p, 'Показувати');
    await box.ensureVisible();
    await box.click();
  }

  /// Whether the box of the column [label] can change (the last column
  /// shown cannot be hidden).
  bool canToggle(String label) {
    final p = labels.indexOf(label);
    final boxes = list.row(p).inside(find.byType(Checkbox)).evaluate();
    return boxes.isNotEmpty &&
        (boxes.first.widget as Checkbox).onChanged != null;
  }
}
