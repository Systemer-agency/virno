// Drives the «Порівняння редакцій» dialog of a list (`NormCompareDialog`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norm_compare_dialog/norm_compare_dialog.dart';

import '../../../../../harness_core/harness.dart';

class NormCompareDialogHarness extends AppDialogHarness {
  NormCompareDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NormCompareDialogHarness>(
    'порівняння редакцій',
    _isDialog,
    NormCompareDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is NormCompareDialog;

  /// «Редакція з … проти редакції з …: додано …».
  String get summary =>
      byKey(WidgetHarness.kind, const Key('norm-compare-summary')).text;

  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('norm-compare-table'));
}
