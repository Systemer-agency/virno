// Harness of «Перевірка собівартості» (`CostingCheckPage`, a page of the
// shell): the result of the check, the table of the differences (Enter
// opens the document), the recalculation and «←».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/inventory/costing_check_page/costing_check_page.dart';

import '../../../harness_core/harness.dart';

class CostingCheckPageHarness extends Harness {
  CostingCheckPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CostingCheckPageHarness>(
    'перевірка собівартості',
    _isPage,
    CostingCheckPageHarness.new,
  );

  static bool _isPage(Widget w) => w is CostingCheckPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «←» «Назад»: the page it was opened from.
  ToolbarIconButtonHarness get backButton => page.backButton;

  /// «Розбіжностей немає: …».
  WidgetHarness get ok => byKey(WidgetHarness.kind, const Key('costing-ok'));

  /// «Знайдено розбіжностей: N».
  WidgetHarness get diffCount =>
      byKey(WidgetHarness.kind, const Key('costing-diff-count'));

  /// The summary of the recalculation.
  WidgetHarness get recalcSummary =>
      byKey(WidgetHarness.kind, const Key('costing-recalc-summary'));

  /// The differences: a row each, Enter opens the document.
  DenseTableHarness get diffs =>
      byKey(DenseTableHarness.kind, const Key('costing-diffs'));

  ButtonHarness get recalculateButton =>
      button(const Key('action-recalculate'));

  /// «Перевірити ще раз» (Ctrl+Shift+F5).
  ButtonHarness get recheckButton => button(const Key('action-recheck'));

  Future<void> recalculate() => recalculateButton.tap();
  Future<void> recheck() => recheckButton.tap();
}
