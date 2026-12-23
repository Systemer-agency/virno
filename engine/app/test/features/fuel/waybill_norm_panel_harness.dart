// Drives the norm panel of a waybill (`WaybillNormPanel`): the calculation by
// segments and the totals (norm, actual, over the norm, saving); and the
// waybill form around it (`WaybillWithNorm`): the panel collapsed into a strip
// and expanded again.
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/fuel/waybill_norm_panel.dart';

import '../../harness_core/harness.dart';

class WaybillNormPanelHarness extends Harness {
  WaybillNormPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<WaybillNormPanelHarness>(
    'розрахунок норми',
    _isPanel,
    WaybillNormPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is WaybillNormPanel;

  /// «Перевитрата … л» in the warning tone (absent within the norm).
  StatusBadgeHarness get overNorm =>
      byKey(StatusBadgeHarness.kind, const Key('waybill-over-norm'));

  /// «Економія … л».
  StatusBadgeHarness get economy =>
      byKey(StatusBadgeHarness.kind, const Key('waybill-economy'));

  /// The warnings of `fuel.norm.calculate` (a coefficient without an
  /// order, a norm not found).
  ServerNoticesHarness get warnings =>
      byKey(ServerNoticesHarness.kind, const Key('waybill-norm-warnings'));

  /// The button «Згорнути розрахунок норми» of the panel header.
  ToolbarIconButtonHarness get collapseButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('waybill-norm-collapse'));
}

/// The waybill form with the norm panel: the fields, the panel or the strip
/// of the collapsed panel.
class WaybillWithNormHarness extends Harness {
  WaybillWithNormHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<WaybillWithNormHarness>(
    'форма з розрахунком норми',
    _isForm,
    WaybillWithNormHarness.new,
  );

  static bool _isForm(Widget w) => w is WaybillWithNorm;

  /// The expanded panel (absent when collapsed).
  WaybillNormPanelHarness get panel => first(WaybillNormPanelHarness.kind);

  /// The button of the collapsed strip that expands the panel (absent when
  /// expanded).
  ToolbarIconButtonHarness get expandButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('waybill-norm-expand'));

  /// Alt+N collapses or expands the panel.
  Future<void> toggleByKey() => keys.alt(LogicalKeyboardKey.keyN);
}
