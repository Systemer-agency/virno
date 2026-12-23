// Drives «Відповідність вимогам вручну» (`DiiaCityComplianceDialog`): the two
// marks, the basis and «Записати (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/diia_city/diia_city_compliance_dialog/diia_city_compliance_dialog.dart';

import '../../../harness_core/harness.dart';

class DiiaCityComplianceDialogHarness extends AppDialogHarness {
  DiiaCityComplianceDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DiiaCityComplianceDialogHarness>(
    'відповідність вимогам Дія Сіті вручну',
    _isDialog,
    DiiaCityComplianceDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is DiiaCityComplianceDialog;

  /// «Записати (Ctrl+Enter)».
  BusyButtonHarness get saveButton =>
      byKey(BusyButtonHarness.kind, const Key('diia-compliance-save'));
}
