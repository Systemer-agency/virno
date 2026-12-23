// Harness for the `vat` part of the «Нова організація» wizard
// (`vat_setup.dart`), built on the wizard harness: the «ПДВ» step, its fields
// by draft path and the «ПДВ» tab of «Залишки».
import 'package:oblik/features/vat/vat_setup/vat_setup.dart';

import '../../../harness_core/harness.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

extension VatSetupHarness on SetupWizardPageHarness {
  /// The step «ПДВ» in the list of the steps.
  WidgetHarness get vatStep => step(vatSetupStep.name);

  /// «Платник ПДВ».
  FieldHarness get vatPayer => field('vat.vatPayer');

  /// «ІПН платника ПДВ».
  TextFieldHarness get vatIpn => input('vat.ipn');

  /// The tab «ПДВ» of «Залишки».
  Future<void> openVatTab() => openBalanceTab(vatBalanceTab.name);

  /// «Реєстраційна сума ΣНакл…» of the tab «ПДВ».
  TextFieldHarness get seaBalance => input('balances.sea.sigmaNakl');

  /// «Частка оподатковуваних операцій за попередній рік, %».
  TextFieldHarness get previousYearShare =>
      input('balances.sea.previousYearShare');
}
