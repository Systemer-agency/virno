// Drives «Облік» in the settings (`period_policy_view.dart`): the change lock
// date. The accounting policy has a separate harness
// (`accounting_policy_card/accounting_policy_card_harness.dart`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/period_policy_view.dart';

import '../../../harness_core/harness.dart';

/// `PeriodLockCard`: «Дата заборони змін».
class PeriodLockCardHarness extends Harness {
  PeriodLockCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PeriodLockCardHarness>(
    'дата заборони змін',
    _isCard,
    PeriodLockCardHarness.new,
  );

  static bool _isCard(Widget w) => w is PeriodLockCard;

  /// The date field (`lock-date:<current lock date>`).
  FieldHarness dateField(String current) =>
      byKey(FieldHarness.kind, ValueKey('lock-date:$current'));

  /// «Встановити» (the action `setLock`).
  ButtonHarness get applyButton => button(const Key('action-setLock'));

  /// «Зняти заборону» (the action `clearLock`).
  DangerButtonHarness get clearButton =>
      byKey(DangerButtonHarness.kind, const Key('action-clearLock'));

  /// «Зараз: …» (`lock-current`).
  String get current =>
      byKey(WidgetHarness.kind, const Key('lock-current')).value;

  /// The confirmation for opening a period (on the screen).
  ConfirmDialogHarness get confirmDialog => screen.confirmDialog;
}
