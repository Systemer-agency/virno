// Drives the question asked before changing the versions of a norm
// (`NormClosedMonthsDialog`): the closed months the server named.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norm_closed_months_dialog/norm_closed_months_dialog.dart';

import '../../../../../harness_core/harness.dart';

class NormClosedMonthsDialogHarness extends AppDialogHarness {
  NormClosedMonthsDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NormClosedMonthsDialogHarness>(
    'питання про закриті місяці',
    _isDialog,
    NormClosedMonthsDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is NormClosedMonthsDialog;

  /// What is being done.
  String get what =>
      byKey(WidgetHarness.kind, const Key('norm-closed-months-what')).text;

  /// The server's warning with the months.
  ServerNoticesHarness get warning =>
      byKey(ServerNoticesHarness.kind, const Key('norm-closed-months-notices'));

  /// Why the change cannot be saved (no right to change closed months).
  NoticeBannerHarness get refusal =>
      byKey(NoticeBannerHarness.kind, const Key('norm-closed-months-refusal'));

  /// The write button.
  ButtonHarness get okButton => button(const Key('norm-closed-months-ok'));

  Future<void> ok() => okButton.tap();

  /// Whether «Скасувати» has the focus (a dangerous change).
  bool get cancelHasFocus => dismissButton.hasFocus;
}
