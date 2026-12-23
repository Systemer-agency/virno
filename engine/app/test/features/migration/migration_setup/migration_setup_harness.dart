// Drives the `migration` part of the «Нова організація» wizard
// (`migration_setup.dart`) on top of the wizard harness: the «З BAS / 1С» tab
// of «Залишки», its flag and buttons.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/migration/migration_setup/migration_setup.dart';

import '../../../harness_core/harness.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

extension MigrationSetupHarness on SetupWizardPageHarness {
  /// The tab «З BAS / 1С» of «Залишки».
  Future<void> openBasTab() => openBalanceTab(basBalanceTab.name);

  /// Clicks «Перенести залишки з BAS / 1С після створення».
  Future<void> toggleFromBas() => toggle(fromBasPath);

  /// The line under the title of «Залишки» about the balances of BAS / 1С.
  WidgetHarness get basHint =>
      byKey(WidgetHarness.kind, const Key('setup-bas-hint'));
}
