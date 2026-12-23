// Harnesses of the closing dialogs (`closing_dialogs.dart`): «Закриття місяця:
// …» with the lock, «Відкрити місяць: …», «Закриття <рік> року» and the result
// of a preview or a run. The dialogs are built by `show…` functions, so each is
// found by the key of its `AppDialog`.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';
import '../../closing_impact_panel/closing_impact_panel_harness.dart';

/// The month closing dialog: the lock checkbox and the confirmation.
class CloseMonthDialogHarness extends AppDialogHarness {
  CloseMonthDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CloseMonthDialogHarness>(
    'закриття місяця',
    _isDialog,
    CloseMonthDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Встановити дату заборони редагування …».
  WidgetHarness get lock => byKey(WidgetHarness.kind, const Key('close-lock'));

  ButtonHarness get confirmButton => button(const Key('close-month-confirm'));

  /// The size of the dialog: large only with the report on the impact of a
  /// re-closing (its tables), otherwise as high as its content.
  DialogSize get dialogSize => widgetAs<AppDialog>().size;

  /// What a re-closing would change: «Порахувати» or the
  /// report already computed.
  ClosingImpactPanelHarness get impactPanel =>
      first(ClosingImpactPanelHarness.kind);

  /// The report of what a re-closing would change.
  ClosingImpactViewHarness get impact => first(ClosingImpactViewHarness.kind);

  Future<void> toggleLock() => lock.tap();

  @override
  Future<void> confirm() => confirmButton.tap();
}

/// The run of a plan: the step in progress and «Зупинити».
class PlanRunDialogHarness extends AppDialogHarness {
  PlanRunDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PlanRunDialogHarness>(
    'виконання плану закриття',
    _isDialog,
    PlanRunDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Крок 2 з 13: Перезакрити січень 2026».
  WidgetHarness get step =>
      byKey(WidgetHarness.kind, const Key('plan-run-step'));

  ButtonHarness get stopButton => button(const Key('plan-run-stop'));

  Future<void> stop() => stopButton.tap();
}

/// The result of a closing run: sections, the server's error, «Закрити»,
/// «Закрити місяць» after a preview.
class ClosingResultDialogHarness extends AppDialogHarness {
  ClosingResultDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ClosingResultDialogHarness>(
    'результат закриття',
    _isDialog,
    ClosingResultDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The error of the run under the summary.
  WidgetHarness get runError =>
      byKey(WidgetHarness.kind, const Key('closing-run-error'));

  /// The entries a step wrote (a preview shows them before the closing
  /// saves anything): Дт, Кт, Сума, Зміст.
  DenseTableHarness entries(String step) =>
      byKey(DenseTableHarness.kind, Key('closing-entries-$step'));

  /// The steps of the run (the first table of the dialog).
  DenseTableHarness get steps => first(DenseTableHarness.kind);

  /// The violated rules of an error 1008: what each rule found and
  /// «Відкрити документ».
  WidgetHarness get violations =>
      byKey(WidgetHarness.kind, const Key('closing-violations'));

  /// Why the action after the preview («Закрити місяць») cannot run now: the
  /// server's reason, shown instead of the button.
  WidgetHarness get proceedBlocked =>
      byKey(WidgetHarness.kind, const Key('result-proceed-blocked'));

  /// «Діагностика й проводки кроків — під таблицею…».
  WidgetHarness get detailsHint =>
      byKey(WidgetHarness.kind, const Key('closing-details-hint'));

  ButtonHarness get proceedButton => button(const Key('result-proceed'));
  ButtonHarness get closeResultButton => button(const Key('result-close'));

  Future<void> proceed() => proceedButton.tap();
  Future<void> closeResult() => closeResultButton.tap();
}

/// The closing dialogs on the screen, each found by its key.
extension ClosingDialogs on Harness {
  /// «Закриття місяця: …» (the lock checkbox, «Закрити …»).
  CloseMonthDialogHarness get closeMonthDialog =>
      byKey(CloseMonthDialogHarness.kind, const Key('close-month-dialog'));

  /// The run of a plan: «Крок 3 з 13: …», «Зупинити».
  PlanRunDialogHarness get planRunDialog =>
      byKey(PlanRunDialogHarness.kind, const Key('plan-run-dialog'));

  /// «Відкрити місяць: …».
  ConfirmDialogHarness get reopenDialog =>
      byKey(ConfirmDialogHarness.kind, const Key('reopen-dialog'));

  /// The reminder of «Відкрити місяць» about the reports already exported
  /// for the months.
  WidgetHarness get reopenFiledNotice =>
      byKey(WidgetHarness.kind, const Key('reopen-filed'));

  /// «Закриття <рік> року».
  ConfirmDialogHarness get closeYearDialog =>
      byKey(ConfirmDialogHarness.kind, const Key('close-year-dialog'));

  /// The result of a preview or a run.
  ClosingResultDialogHarness get closingResultDialog => byKey(
    ClosingResultDialogHarness.kind,
    const Key('closing-result-dialog'),
  );
}
