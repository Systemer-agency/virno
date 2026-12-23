// Drives «Податковий борг» (`DiiaCityTaxDebtDialog`): the mark, the ground and
// «Записати (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/diia_city/diia_city_tax_debt_dialog/diia_city_tax_debt_dialog.dart';

import '../../../harness_core/harness.dart';

class DiiaCityTaxDebtDialogHarness extends AppDialogHarness {
  DiiaCityTaxDebtDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DiiaCityTaxDebtDialogHarness>(
    'податковий борг резидента Дія Сіті',
    _isDialog,
    DiiaCityTaxDebtDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is DiiaCityTaxDebtDialog;

  /// «Записати (Ctrl+Enter)».
  BusyButtonHarness get saveButton =>
      byKey(BusyButtonHarness.kind, const Key('diia-tax-debt-save'));
}
