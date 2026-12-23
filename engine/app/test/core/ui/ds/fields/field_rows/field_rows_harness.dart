import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsFieldRows`: rows of fields edited in place, «Додати рядок» under
/// them; Del on a row deletes it after a question, Ins adds a row.
class DsFieldRowsHarness extends Harness {
  DsFieldRowsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFieldRowsHarness>(
    'рядки полів',
    _isRows,
    DsFieldRowsHarness.new,
  );

  static bool _isRows(Widget w) => w is DsFieldRows;

  static bool _isRow(Widget w) =>
      w is Focus &&
      (w.focusNode?.debugLabel?.startsWith('field-row ') ?? false);

  int get rowCount => widgetAs<DsFieldRows>().rowCount;

  /// Row [index]: its fields and its delete button.
  WidgetHarness row(int index) => child(
    WidgetHarness.kind,
    inside(find.byWidgetPredicate(_isRow)).at(index),
    'рядок ${index + 1}',
  );

  /// The text field [field] (from 0) of row [index].
  TextFieldHarness textField(int index, int field) =>
      row(index).at(TextFieldHarness.kind, field);

  /// The list [field] (from 0) of row [index].
  DsDropdownHarness dropdown(int index, int field) =>
      row(index).at(DsDropdownHarness.kind, field);

  /// The delete button of row [index] (for the mouse).
  ToolbarIconButtonHarness removeButton(int index) =>
      row(index).first(ToolbarIconButtonHarness.kind);

  /// «Додати рядок (Ins)».
  ButtonHarness get addButton => where(
    ButtonHarness.kind,
    (b) => b.label.startsWith(widgetAs<DsFieldRows>().addLabel),
    what: '«${widgetAs<DsFieldRows>().addLabel}»',
  );

  /// The row that holds the keyboard focus, `null` when none does.
  int? get focusedRow {
    for (var i = 0; i < rowCount; i++) {
      if (row(i).hasFocus) return i;
    }
    return null;
  }

  /// Del: asks to delete the row with the focus.
  Future<void> deleteRow() => keys.deleteRow();

  /// Ins: a new row.
  Future<void> insertRow() => keys.insertRow();
}

/// Drives `DsRowField`, a field in a row of named `DsFieldRows`: the cell
/// `table:<name>/<row>/field:<field>` of a table part. It reads its row from
/// its `DsFieldRowScope`.
class DsRowFieldHarness extends Harness {
  DsRowFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsRowFieldHarness>(
    'поле рядка',
    _isRowField,
    DsRowFieldHarness.new,
  );

  static bool _isRowField(Widget w) => w is DsRowField;

  /// The name of the field in the row (`amount`).
  String get field => widgetAs<DsRowField>().field;

  DsFieldRowScope? get _scope =>
      element.findAncestorWidgetOfExactType<DsFieldRowScope>();

  /// The name of the rows (`DsFieldRows.name`), `null` outside named rows.
  String? get table => _scope?.table;

  /// The position of the row, from 0; `null` outside named rows.
  int? get row => _scope?.row;

  /// The text field of the cell.
  TextFieldHarness get textField => first(TextFieldHarness.kind);
}
