// Drives the reset card of the open database (`BaseResetCard`, in
// «Адміністрування → Ця база» and the «База даних» settings tab): the open
// database, «Скинути базу…» and its dialog (`ResetBaseDialog`, also used by the
// list of databases on the login screen).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/base_reset_card/base_reset_card.dart';

import '../../../core/ui/ds/dialogs/confirm_phrase/confirm_phrase_harness.dart';
import '../../../harness_core/harness.dart';
import '../../bases/base_dialogs/base_dialogs_harness.dart';

/// Drives `BaseResetCard`: the open database and «Скинути базу…».
class BaseResetCardHarness extends Harness {
  BaseResetCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BaseResetCardHarness>(
    'картка бази даних',
    _isCard,
    BaseResetCardHarness.new,
  );

  static bool _isCard(Widget w) => w is BaseResetCard;

  /// «Відкрита база: «demo.db»» (`reset-base-name`).
  String get baseName =>
      byKey(WidgetHarness.kind, const Key('reset-base-name')).value;

  /// «Скинути базу…» (the action `resetBase`).
  DangerButtonHarness get resetButton =>
      byKey(DangerButtonHarness.kind, const Key('action-resetBase'));

  /// «Скинути базу…»: the dialog is on the screen.
  Future<ResetBaseDialogHarness> reset() async {
    await resetButton.tap();
    return screen.first(ResetBaseDialogHarness.kind);
  }
}

/// Drives `ResetBaseDialog`: the mode, the template and the typed database
/// name.
class ResetBaseDialogHarness extends AppDialogHarness {
  ResetBaseDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ResetBaseDialogHarness>(
    'скидання бази',
    _isDialog,
    ResetBaseDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is ResetBaseDialog;

  /// «Скинути» (`confirm-action`).
  ButtonHarness get confirmButton => button(const Key('confirm-action'));

  /// «Назва бази» (the field `confirmName`).
  FieldHarness get nameField => field('confirmName');

  /// Types the database name to confirm.
  Future<void> typeName(String name) => nameField.enterText(name);

  /// The name to retype: its sample and «Копіювати».
  DsConfirmPhraseHarness get phrase => single(DsConfirmPhraseHarness.kind);

  /// The template, «Обсяг даних» and the year (shown in the template mode).
  DemoTemplatePickerHarness get templates =>
      first(DemoTemplatePickerHarness.kind);

  /// «демо-підприємством» (`reset-mode-template`).
  Future<void> chooseTemplateMode() =>
      byKey(WidgetHarness.kind, const Key('reset-mode-template')).tap();
}
