// Harness of «Податок на прибуток: режим <рік> року»
// (`showProfitTaxRegimeDialog`): the income of the previous year, the
// period and the differences, the negative value of the past years.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

class ProfitTaxRegimeDialogHarness extends AppDialogHarness {
  ProfitTaxRegimeDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ProfitTaxRegimeDialogHarness>(
    'режим податку на прибуток',
    _isDialog,
    ProfitTaxRegimeDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Дохід <рік> року: …».
  WidgetHarness get income =>
      byKey(WidgetHarness.kind, const Key('regime-income'));

  /// «Звітний період <рік>: …».
  WidgetHarness get period =>
      byKey(WidgetHarness.kind, const Key('regime-period'));

  /// «Податкові різниці: …».
  WidgetHarness get differences =>
      byKey(WidgetHarness.kind, const Key('regime-differences'));

  /// «На 01.01.<рік>: … грн (…); зараховано в році: …».
  WidgetHarness get taxLoss =>
      byKey(WidgetHarness.kind, const Key('tax-loss-state'));

  FieldHarness get incomeInput => field('income');
  ButtonHarness get incomeSaveButton => button(const Key('action-saveIncome'));

  FieldHarness get taxLossInput => field('loss');
  ButtonHarness get taxLossSaveButton =>
      button(const Key('action-saveTaxLoss'));

  /// Types the income of the previous year and records it.
  Future<void> saveIncome(String text) async {
    await incomeInput.enterText(text);
    await incomeSaveButton.tap();
  }

  /// Types the negative value on 01.01 and records it.
  Future<void> saveTaxLoss(String text) async {
    await taxLossInput.enterText(text);
    await taxLossSaveButton.tap();
  }
}
