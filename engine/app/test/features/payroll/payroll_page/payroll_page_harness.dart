// Harness of «Зарплата» (`PayrollPage`): «Розрахувати», the accruals of the
// period, the tabs with the embedded reports and the payslips.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/payroll/payroll_page/payroll_page.dart';

import '../../../harness_core/harness.dart';

class PayrollPageHarness extends Harness {
  PayrollPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PayrollPageHarness>(
    'зарплата',
    _isPage,
    PayrollPageHarness.new,
  );

  static bool _isPage(Widget w) => w is PayrollPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// The buttons of the page.
  ActionButtonsHarness get actions => first(ActionButtonsHarness.kind);

  /// «Розрахувати за … (Ctrl+Enter)».
  ButtonHarness get calculateButton => actions.action('calculate');

  /// The question before a recalculation (it lives in the overlay).
  ConfirmDialogHarness get recalcDialog => screen.byKey(
    ConfirmDialogHarness.kind,
    const Key('payroll-recalc-dialog'),
  );

  /// «Розрахувати ще раз» of [recalcDialog].
  ButtonHarness get recalcConfirmButton =>
      screen.button(const Key('payroll-recalc-confirm'));

  /// The chip of the accrual [id].
  WidgetHarness accrual(String id) =>
      byKey(WidgetHarness.kind, Key('accrual-$id'));

  /// The report table of the visible tab.
  ReportTableHarness get report => first(ReportTableHarness.kind);

  /// The report error of the visible tab (with «Повторити»).
  ErrorPanelHarness get error => first(ErrorPanelHarness.kind);

  /// The employees of «Розрахункові листки».
  DenseTableHarness get employees =>
      byKey(DenseTableHarness.kind, const Key('payslip-employees'));
}
