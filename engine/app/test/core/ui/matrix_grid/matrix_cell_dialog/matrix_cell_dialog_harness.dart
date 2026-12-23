// Drives the editor of a single matrix cell (`MatrixCellDialog`, Enter / F2 in
// `MatrixGrid`): one line of fields (the value and its details) per row of the
// cell, «Додати» (Ins), «Готово (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/matrix_grid/matrix_cell_dialog/matrix_cell_dialog.dart';

import '../../../../harness_core/harness.dart';

/// `MatrixCellDialog`: the rows of one cell, a line of fields each.
class MatrixCellDialogHarness extends AppDialogHarness {
  MatrixCellDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MatrixCellDialogHarness>(
    'клітинка матриці',
    _isDialog,
    MatrixCellDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is MatrixCellDialog;

  /// «Додати» adds a row to the cell (Ins does the same).
  ButtonHarness get addButton =>
      byKey(ButtonHarness.kind, const Key('matrix-cell-add'));

  /// Whether the cell may hold several rows (the add button is there).
  bool get canAdd => addButton.exists;

  /// The lines: Del on a line removes it after a question, Ins adds one.
  DsFieldRowsHarness get lines => first(DsFieldRowsHarness.kind);

  /// The field [name] of the line [i].
  FieldHarness field(int i, String name) =>
      byKey(FieldHarness.kind, ValueKey('matrix-cell-$i-$name'));

  /// The error under the field [name] of the line [i], `null` if none.
  String? fieldError(int i, String name) => field(i, name).errorText;

  ButtonHarness get okButton =>
      byKey(ButtonHarness.kind, const Key('matrix-cell-ok'));
}
