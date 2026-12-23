// Drives the `fop` part of the «Нова організація» wizard (`fop_setup.dart`), on
// top of the wizard harness: the tab «Дохід з початку року» of «Залишки» and
// its amounts by quarter.
import 'package:oblik/features/fop/fop_setup/fop_setup.dart';

import '../../../harness_core/harness.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

extension FopSetupHarness on SetupWizardPageHarness {
  /// The tab «Дохід з початку року» of «Залишки».
  Future<void> openFopOpeningTab() => openBalanceTab(fopOpeningTab.name);

  /// The income of the quarter [q] (`fopOpening.q<q>.income`).
  TextFieldHarness fopIncome(int q) => input('$fopOpeningPath.q$q.income');
}
