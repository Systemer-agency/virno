// Harness of «Нумерація документів» (`NumberingPage`): the kinds of
// documents with their last, start and next numbers, the year, the search,
// «Змінити початковий номер» and its dialog (a `FormDialog`).
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/numbering_page/numbering_page.dart';

import '../../../harness_core/harness.dart';

class NumberingPageHarness extends Harness {
  NumberingPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NumberingPageHarness>(
    'нумерація документів',
    _isPage,
    NumberingPageHarness.new,
  );

  static bool _isPage(Widget w) => w is NumberingPage;

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  /// `grid:settings.numbering`.
  DenseTableHarness get table => list.table;

  /// «Пошук за видом документа».
  DsSearchFieldHarness get search =>
      byKey(DsSearchFieldHarness.kind, const Key('numbering-search'));

  /// «Рік».
  DsDropdownHarness get year =>
      byKey(DsDropdownHarness.kind, const Key('numbering-year'));

  /// «Змінити початковий номер (F2)».
  ButtonHarness get changeButton => list.action('open');

  /// «Лише перегляд»: the user may not set the starting number.
  StatusBadgeHarness get readOnlyBadge =>
      byKey(StatusBadgeHarness.kind, const Key('numbering-read-only'));

  /// The row of document type [label].
  DenseRowHarness row(String label) => table.rowWithText(label);

  /// The cell [column] of the kind [label].
  GridCellHarness cell(String label, String column) => row(label).cell(column);

  /// The keyboard on the row [label].
  Future<void> focusRow(String label) => row(label).select();

  /// F2 in the table: the starting-number dialog for the type under the cursor.
  Future<FormDialogHarness> edit() async {
    await press(LogicalKeyboardKey.f2);
    return screen.first(FormDialogHarness.kind);
  }
}
