// Harness of «Дія Сіті» in the card of an organization
// (`DiiaCityStatusPanel`): the status in force, the history of the records
// and «Новий запис (Ins)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/diia_city/diia_city_status_panel/diia_city_status_panel.dart';

import '../../../harness_core/harness.dart';

class DiiaCityStatusPanelHarness extends Harness {
  DiiaCityStatusPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DiiaCityStatusPanelHarness>(
    'Дія Сіті в картці організації',
    _isPanel,
    DiiaCityStatusPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is DiiaCityStatusPanel;

  /// The status in force on the working date.
  StatusBadgeHarness get current =>
      byKey(StatusBadgeHarness.kind, const Key('diia-status-current'));

  /// The records of `diia_city_status`, oldest first.
  DenseTableHarness get history =>
      byKey(DenseTableHarness.kind, const Key('diia-status-history'));

  /// «Новий запис (Ins)».
  ButtonHarness get newButton =>
      first(ActionButtonsHarness.kind).action('create');
}
