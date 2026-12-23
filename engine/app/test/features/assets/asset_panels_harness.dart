// Harnesses of the fixed asset panels (`AssetPanels` under the card of a
// fixed asset) and of the depreciation preview of the month closing.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/assets/asset_panels.dart';
import 'package:oblik/features/closing/closing_steps_view.dart';

import '../../harness_core/harness.dart';
import 'depreciation_preview_page/depreciation_preview_page_harness.dart';

/// `AssetPanels`: «Стан на дату» and «Графік амортизації».
class AssetPanelsHarness extends Harness {
  AssetPanelsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AssetPanelsHarness>(
    'панелі необоротного активу',
    _isPanels,
    AssetPanelsHarness.new,
  );

  static bool _isPanels(Widget w) => w is AssetPanels;

  SectionTabsHarness get tabs => first(SectionTabsHarness.kind);

  WidgetHarness tab(String key) => byKey(WidgetHarness.kind, Key(key));

  /// «На дату» of the panels.
  WidgetHarness get dateField =>
      byKey(WidgetHarness.kind, const ValueKey('asset-date'));

  /// The value of the balance [key] (`acc-cost`, `tax-book` …) as shown.
  String balance(String key) => byKey(WidgetHarness.kind, Key(key)).value;

  /// «Графік амортизації».
  Future<void> showSchedule() => tab('asset-tab-schedule').tap();

  /// The table of the schedule.
  DenseTableHarness get schedule => first(DenseTableHarness.kind);
}

/// The month closing as far as the depreciation step needs it: the table
/// of the steps and «Розрахунок за активами».
class ClosingDepreciationHarness extends Harness {
  ClosingDepreciationHarness(WidgetTester tester)
    : super(tester, ScreenHarness(tester).root, 'закриття місяця');

  DenseTableHarness get steps =>
      first(WidgetHarness.ofType<ClosingStepsTable>())
          .first(DenseTableHarness.kind);

  /// Selects the step [label] in the table of the steps.
  Future<void> selectStep(String label) => steps.rowWithText(label).select();

  ButtonHarness get previewButton =>
      button(const Key('depreciation-preview-open'));

  /// «Розрахунок за активами»: the page of the calculation.
  Future<DepreciationPreviewPageHarness> openPreview() async {
    await previewButton.tap();
    return screen.depreciationPreview;
  }
}
