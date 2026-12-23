// Harness of a counterparty's contracts in its card
// (`CounterpartyContractsPanel`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/catalogs/catalog_item_page/counterparty_contracts_panel.dart';

import '../../../harness_core/harness.dart';

class CounterpartyContractsPanelHarness extends Harness {
  CounterpartyContractsPanelHarness(
    super.tester,
    super.root,
    super.description,
  );

  static const kind = HarnessKind<CounterpartyContractsPanelHarness>(
    'договори контрагента',
    _isPanel,
    CounterpartyContractsPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is CounterpartyContractsPanel;

  /// The contract list.
  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('counterparty-contracts'));

  /// «Створити договір (Ins)» (`action-createContract`).
  ButtonHarness get newContractButton =>
      byKey(ButtonHarness.kind, const Key('action-createContract'));
}
