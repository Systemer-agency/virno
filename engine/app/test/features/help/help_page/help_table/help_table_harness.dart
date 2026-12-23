// Harness of a table of a page of the help (`HelpTable`): «Копіювати
// таблицю» over it under the mouse or after a touch.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/help/help_page/help_table/help_table.dart';

import '../../../../harness_core/harness.dart';

class HelpTableHarness extends Harness {
  HelpTableHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelpTableHarness>(
    'таблиця довідки',
    _isTable,
    HelpTableHarness.new,
  );

  static bool _isTable(Widget w) => w is HelpTable;

  /// «Копіювати таблицю» (`help-table-copy`): there while the mouse is over
  /// the table or after a touch of it.
  ButtonHarness get copyButton =>
      byKey(ButtonHarness.kind, const Key('help-table-copy'));

  /// The mouse over the table, then «Копіювати таблицю».
  Future<void> copyWithMouse() async {
    await hover();
    await copyButton.click();
  }
}
