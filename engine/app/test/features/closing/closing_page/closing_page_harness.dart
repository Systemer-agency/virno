// Harness of «Закриття періоду» (`ClosingPage`): the months of the year,
// the panel of the selected month (its commands, the steps and their
// diagnostics) and the dialogs of closing, reopening and their results.
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/closing/closing_page/closing_page.dart';
import 'package:oblik/features/closing/diagnostic_view.dart';

import '../../../harness_core/harness.dart';
import '../../assets/depreciation_preview_page/depreciation_preview_page_harness.dart';
import '../../inventory/costing_check_page/costing_check_page_harness.dart';
import '../closing_impact_panel/closing_impact_panel_harness.dart';
import 'closing_dialogs/closing_dialogs_harness.dart';
import '../../profit_tax/profit_tax_regime_dialog/profit_tax_regime_dialog_harness.dart';

export '../closing_impact_panel/closing_impact_panel_harness.dart';
export 'closing_dialogs/closing_dialogs_harness.dart';

class ClosingPageHarness extends Harness {
  ClosingPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ClosingPageHarness>(
    'закриття періоду',
    _isPage,
    ClosingPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ClosingPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  // ---- the year -----------------------------------------------------------

  /// The tile of [period] (`2026-03`) in the month grid.
  WidgetHarness month(String period) =>
      byKey(WidgetHarness.kind, Key('month-$period'));

  /// Clicks the tile of [period].
  Future<void> selectMonth(String period) => month(period).tap();

  /// The texts of the [period] tile that its width cuts off (`…`); there are
  /// none at 1100–1280 px (such as «Потребує пере…»).
  List<String> monthCutTexts(String period) => [
    for (final e in [
      month(period).element,
      ...descendantsOf(month(period).element),
    ])
      if (e.renderObject case final RenderParagraph p when p.didExceedMaxLines)
        p.text.toPlainText(),
  ];

  /// Why the selected month needs the accountant.
  NoticeBannerHarness get monthNote =>
      byKey(NoticeBannerHarness.kind, const Key('month-note'));

  /// The line under the months («Закрито 2 з 12 місяців · …»).
  WidgetHarness get yearSummary =>
      byKey(WidgetHarness.kind, const Key('closing-year-summary'));

  /// The year shown between «‹» and «›».
  WidgetHarness get year =>
      byKey(WidgetHarness.kind, const Key('closing-year'));

  /// What the page is doing now (`status:closing-busy`): «Закриття року… крок 7
  /// з 13».
  WidgetHarness get busy =>
      byKey(WidgetHarness.kind, const Key('closing-busy'));

  ButtonHarness get closeYearButton => button(const Key('action-closeYear'));

  /// «Розрахунок за активами» next to the diagnostics of the step
  /// `assets.depreciation` (the processor of assets).
  ButtonHarness get depreciationPreviewButton =>
      button(const Key('depreciation-preview-open'));

  /// The button of the processor [code] that no module draws: the generic
  /// `ProcessorPage` (`action-processor-<code>` among the actions of the
  /// page).
  ButtonHarness genericProcessorButton(String code) =>
      button(Key('action-processor-$code'));

  ButtonHarness get costingCheckButton =>
      button(const Key('action-costingCheck'));

  // ---- the month ------------------------------------------------------------

  /// «Березень 2026 — Відкритий».
  SectionTitleHarness get monthTitle =>
      byKey(SectionTitleHarness.kind, const Key('month-title'));

  ButtonHarness get previewButton => button(const Key('action-preview'));
  ButtonHarness get closeButton => button(const Key('action-closeMonth'));
  ButtonHarness get reopenButton => button(const Key('action-reopen'));
  ButtonHarness get profitTaxRegimeButton =>
      button(const Key('profit-tax-regime'));

  /// The explanation of a month before the start of accounting.
  WidgetHarness get beforeStart =>
      byKey(WidgetHarness.kind, const Key('closing-before-start'));

  /// «Звіти ▾» of the month.
  WidgetHarness get reportsButton =>
      byKey(WidgetHarness.kind, const Key('closing-reports'));

  /// Opens «Звіти ▾»: the menu is in the overlay.
  Future<MenuHarness> openReports() async {
    await reportsButton.tap();
    return MenuHarness(tester);
  }

  /// «Кроки закриття» / «Що зміниться після перезакриття» of a closed
  /// month.
  AppTabBarHarness get tabs =>
      byKey(AppTabBarHarness.kind, const Key('closing-tabs'));

  /// «Що зміниться після перезакриття» of the month: «Порахувати» or the
  /// report.
  ClosingImpactPanelHarness get impactPanel =>
      first(ClosingImpactPanelHarness.kind);

  /// The report of what a re-closing of the month would change.
  ClosingImpactViewHarness get impact => first(ClosingImpactViewHarness.kind);

  /// Why there is no impact to show: the month is not closed, or no closed
  /// month needs a re-closing.
  WidgetHarness get impactNone =>
      byKey(WidgetHarness.kind, const Key('closing-impact-none'));

  /// The steps of the month.
  DenseTableHarness get steps => first(DenseTableHarness.kind);

  /// The cell `grid:closing.steps/<row>/<column>` of the steps: what the
  /// step at display position [row] shows in [column] (`step`, `status`,
  /// `ranAt`, `diagnostics`).
  String stepCell(int row, String column) =>
      screen.semanticsTextOf('grid:closing.steps/$row/$column');

  /// Selects the step [label] with a click on its row.
  Future<void> selectStep(String label) => steps.rowWithText(label).select();

  /// «Не застосовуються до організації: …» under the steps.
  WidgetHarness get notApplicable =>
      byKey(WidgetHarness.kind, const Key('closing-not-applicable'));

  /// «Показати» / «Сховати» of the folded steps.
  ButtonHarness get notApplicableToggle =>
      button(const Key('closing-not-applicable-toggle'));

  /// «Діагностика: <крок>».
  WidgetHarness get diagnosticsTitle =>
      byKey(WidgetHarness.kind, const Key('diagnostics-title'));

  /// «Крок ще не виконувався. За попереднім переглядом: …» above the
  /// diagnostics of a step the last preview ran.
  WidgetHarness get previewedNote =>
      byKey(WidgetHarness.kind, const Key('diagnostics-previewed'));

  /// Whether the diagnostics have the green tick of a step checked without
  /// remarks.
  bool get diagnosticsAreClean => diagnostics.hasIcon(DsIcons.check);

  /// The selected step's diagnostics (including the empty text).
  WidgetHarness get diagnostics =>
      first(WidgetHarness.ofType<DiagnosticList>());

  /// The diagnostic tiles of the selected step.
  List<DiagnosticTileHarness> get diagnosticTiles =>
      diagnostics.all(DiagnosticTileHarness.kind);

  /// The error of `closing.month.list` with «Повторити».
  ErrorPanelHarness get error => first(ErrorPanelHarness.kind);

  // ---- dialogs (in the overlay) --------------------------------------------

  /// «Закриття місяця: …» (the lock checkbox, «Закрити …»).
  CloseMonthDialogHarness get closeMonthDialog => screen.closeMonthDialog;

  /// «Відкрити місяць: …».
  ConfirmDialogHarness get reopenDialog => screen.reopenDialog;

  /// «Закриття <рік> року».
  ConfirmDialogHarness get closeYearDialog => screen.closeYearDialog;

  /// «Відкрити …» of [reopenDialog].
  ButtonHarness get reopenConfirmButton =>
      screen.button(const Key('reopen-confirm'));

  /// «Закрити рік» of [closeYearDialog].
  ButtonHarness get closeYearConfirmButton =>
      screen.button(const Key('close-year-confirm'));

  /// «Перевірка собівартості», the page over this one.
  CostingCheckPageHarness get costingCheckPage =>
      screen.first(CostingCheckPageHarness.kind);

  /// «Розрахунок за активами», the page over this one.
  DepreciationPreviewPageHarness get depreciationPreviewPage =>
      screen.first(DepreciationPreviewPageHarness.kind);

  /// «Податок на прибуток: режим <рік> року».
  ProfitTaxRegimeDialogHarness get profitTaxRegimeDialog => screen.byKey(
    ProfitTaxRegimeDialogHarness.kind,
    const Key('profit-tax-regime-dialog'),
  );

  Future<CostingCheckPageHarness> openCostingCheck() async {
    await costingCheckButton.tap();
    return costingCheckPage;
  }

  /// «Розрахунок за активами» of the selected step.
  Future<DepreciationPreviewPageHarness> openDepreciationPreview() async {
    await depreciationPreviewButton.tap();
    return depreciationPreviewPage;
  }

  Future<ProfitTaxRegimeDialogHarness> openProfitTaxRegime() async {
    await profitTaxRegimeButton.tap();
    return profitTaxRegimeDialog;
  }

  /// The result of a preview or a run.
  ClosingResultDialogHarness get resultDialog => screen.closingResultDialog;
}

/// `DiagnosticTile`: a message, its cause and fix, a link, the table of the
/// breakdown.
class DiagnosticTileHarness extends Harness {
  DiagnosticTileHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DiagnosticTileHarness>(
    'діагностика',
    _isTile,
    DiagnosticTileHarness.new,
  );

  static bool _isTile(Widget w) => w is DiagnosticTile;

  /// «Відкрити документ» / «Відкрити звіт» of the diagnostic.
  ButtonHarness get link => first(ButtonHarness.kind);

  Future<void> openLink() => link.tap();

  /// The breakdown of the diagnostic's number: the explanation table
  /// `grid:explanation.<code>`.
  DsTraceTableHarness get table => first(DsTraceTableHarness.kind);
}
