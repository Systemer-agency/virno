// Harness of «Розрахунок за активами» (`DepreciationPreviewPage`, a page of
// the shell): the title with the month, the assets, the notes of the
// server, the totals of both ledgers, «Оновити» and «←».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/assets/depreciation_preview_page/depreciation_preview_page.dart';

import '../../../harness_core/harness.dart';

class DepreciationPreviewPageHarness extends Harness {
  DepreciationPreviewPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DepreciationPreviewPageHarness>(
    'розрахунок за активами',
    _isPage,
    DepreciationPreviewPageHarness.new,
  );

  static bool _isPage(Widget w) => w is DepreciationPreviewPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «Амортизація за <місяць> (попередньо)».
  String get title => page.title;

  /// «←» «Назад»: the page it was opened from.
  ToolbarIconButtonHarness get backButton => page.backButton;

  /// The assets of the month.
  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('depreciation-preview-rows'));

  /// «Разом: бухгалтерська … · податкова …».
  WidgetHarness get total =>
      byKey(WidgetHarness.kind, const Key('depreciation-total'));

  /// «Оновити» (Ctrl+Shift+F5).
  ButtonHarness get refreshButton => button(const Key('action-refresh'));
}

extension DepreciationPreviewLookup on Harness {
  /// The page on the screen.
  DepreciationPreviewPageHarness get depreciationPreview =>
      first(DepreciationPreviewPageHarness.kind);
}
