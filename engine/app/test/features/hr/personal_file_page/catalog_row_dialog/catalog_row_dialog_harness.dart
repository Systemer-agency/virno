// Drives the `showCatalogRowDialog` dialog for one row of a catalog item's
// table (a change of the military records, a tenure period): the fields by name
// and «Готово (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

/// The dialog of `showCatalogRowDialog` (a `FormDialog`): a row of a table
/// of a catalog item (the fields by name, «Готово (Ctrl+Enter)»).
class CatalogRowDialogHarness extends FormDialogHarness {
  CatalogRowDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogRowDialogHarness>(
    'рядок таблиці',
    _isDialog,
    CatalogRowDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Готово (Ctrl+Enter)».
  ButtonHarness get okButton => saveButton;
}
