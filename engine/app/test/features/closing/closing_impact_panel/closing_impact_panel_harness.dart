// Harness of «Що зміниться після перезакриття» with its computation
// (`ClosingImpactPanel`): «Порахувати», the progress of the trial re-closing by
// closing steps, the report when it arrives, or why it failed.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/closing/closing_impact_panel/closing_impact_panel.dart';

import '../../../harness_core/harness.dart';
import '../closing_impact_view/closing_impact_view_harness.dart';

export '../closing_impact_view/closing_impact_view_harness.dart';

class ClosingImpactPanelHarness extends Harness {
  ClosingImpactPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ClosingImpactPanelHarness>(
    'звіт впливу перезакриття з розрахунком',
    _isPanel,
    ClosingImpactPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is ClosingImpactPanel;

  /// «Порахувати»: the trial re-closing of the month; busy while it runs.
  BusyButtonHarness get run =>
      byKey(BusyButtonHarness.kind, const Key('closing-impact-run'));

  /// The text before the computation: what it shows and that nothing is
  /// saved.
  WidgetHarness get intro =>
      byKey(WidgetHarness.kind, const Key('closing-impact-start'));

  /// The progress bar of the trial re-closing.
  WidgetHarness get progressBar =>
      byKey(WidgetHarness.kind, const Key('closing-impact-progress-bar'));

  /// The completed share of the bar, 0…1 (`null` if not known yet).
  double? get progressValue =>
      progressBar.widgetAs<LinearProgressIndicator>().value;

  /// «Жовтень 2026: крок 12 з 41 — Перевірка зарплати».
  WidgetHarness get progress =>
      byKey(WidgetHarness.kind, const Key('closing-impact-progress'));

  /// Why the computation failed.
  WidgetHarness get error =>
      byKey(WidgetHarness.kind, const Key('closing-impact-error'));

  /// The report, once computed.
  ClosingImpactViewHarness get report => first(ClosingImpactViewHarness.kind);

  /// Presses «Порахувати».
  Future<void> compute() => run.tap();
}
