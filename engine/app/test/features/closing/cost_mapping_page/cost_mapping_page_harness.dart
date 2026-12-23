// Drives «Відповідність витрат класу 8» (`CostMappingPage`): the register rows
// in force on «На дату» or every change («Усі зміни»), the list actions (Ins,
// F2 / Enter, Del) and their dialog.
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/closing/cost_mapping_page/cost_mapping_page.dart';

import '../../../harness_core/harness.dart';
import '../cost_mapping_dialog/cost_mapping_dialog_harness.dart';

class CostMappingPageHarness extends Harness {
  CostMappingPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CostMappingPageHarness>(
    'відповідність витрат класу 8',
    _isPage,
    CostMappingPageHarness.new,
  );

  static bool _isPage(Widget w) => w is CostMappingPage;

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  /// `grid:closing.costMapping`.
  DenseTableHarness get table => list.table;

  /// «На дату».
  FieldHarness get date => field('asOf');

  /// «Усі зміни».
  DsCheckboxHarness get history =>
      byKey(DsCheckboxHarness.kind, const Key('cost-mapping-history'));

  /// The text under the title: how the closing chooses a row.
  String get hint =>
      byKey(WidgetHarness.kind, const Key('cost-mapping-hint')).value;

  /// The button of the action [id] (`create`, `open`, `markDeletion`,
  /// `refresh`).
  ButtonHarness action(String id) => list.action(id);

  /// The texts of the column [column], top down.
  List<String> column(String column) => table.columnTexts(column);

  /// The keyboard on the first row with [text].
  Future<void> focusRow(String text) => list.selectRow(text);

  /// The dialog of a row on the screen.
  CostMappingDialogHarness get dialog =>
      screen.first(CostMappingDialogHarness.kind);

  /// Ins: the dialog of a new row.
  Future<CostMappingDialogHarness> create() async {
    await press(LogicalKeyboardKey.insert);
    return dialog;
  }

  /// F2 on the selected row: «Змінити з дати».
  Future<CostMappingDialogHarness> change() async {
    await press(LogicalKeyboardKey.f2);
    return dialog;
  }

  /// Enter on the selected row: «Змінити з дати» too.
  Future<CostMappingDialogHarness> changeByEnter() async {
    await press(LogicalKeyboardKey.enter);
    return dialog;
  }

  /// Del on the selected row: «Припинити дію з дати».
  Future<CostMappingDialogHarness> end() async {
    await press(LogicalKeyboardKey.delete);
    return dialog;
  }
}
