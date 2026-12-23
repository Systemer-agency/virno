// Harness of the retail section (`RetailPage`) and its import of Z-reports
// (`ZImportView`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/retail/retail_page/retail_page.dart';

import '../../../harness_core/harness.dart';

class RetailPageHarness extends Harness {
  RetailPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RetailPageHarness>(
    'роздріб',
    _isPage,
    RetailPageHarness.new,
  );

  static bool _isPage(Widget w) => w is RetailPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «Магазин».
  WidgetHarness get store => byKey(WidgetHarness.kind, const Key('z-store'));

  /// «Провести розпізнані звіти».
  WidgetHarness get postCheckbox =>
      byKey(WidgetHarness.kind, const Key('z-post'));

  ButtonHarness get pickButton => button(const Key('action-pickFile'));
  ButtonHarness get pasteButton => button(const Key('z-paste'));
  ButtonHarness get importButton => button(const Key('action-import'));
  ButtonHarness get newStoreButton => button(const Key('retail-new-store'));

  FieldHarness get pasteText => field('zReports');
  ButtonHarness get pasteApplyButton => button(const Key('z-paste-apply'));

  /// «Вставити JSON»: types [json] and applies it.
  Future<void> paste(String json) async {
    await pasteButton.tap();
    await pasteText.enterText(json);
    await pasteApplyButton.tap();
  }

  WidgetHarness get fileError =>
      byKey(WidgetHarness.kind, const Key('z-file-error'));

  /// «Z-звітів у файлі: …» over the preview.
  WidgetHarness get previewSummary =>
      byKey(WidgetHarness.kind, const Key('z-preview-summary'));

  DenseTableHarness get preview =>
      byKey(DenseTableHarness.kind, const Key('z-preview'));

  /// «Результат імпорту».
  TitledCardHarness get result =>
      byKey(TitledCardHarness.kind, const Key('z-result'));
}
