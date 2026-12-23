// Drives the `payroll` part of the «Нова організація» wizard
// (`payroll_setup.dart`) on top of the wizard harness: the «Зарплата» tab of
// «Залишки» and its rows.
import 'package:oblik/features/payroll/payroll_setup/payroll_setup.dart';

import '../../../harness_core/harness.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

extension PayrollSetupHarness on SetupWizardPageHarness {
  /// The tab «Зарплата» of «Залишки».
  Future<void> openPayrollTab() => openBalanceTab(payrollBalanceTab.name);

  /// The field [field] of the first salary row.
  TextFieldHarness payrollField(String field) =>
      balanceField(payrollBalanceTab.name, field);
}
