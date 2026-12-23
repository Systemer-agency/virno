// Drives the report viewer (`ReportViewerPage` → `ReportViewer`): the
// parameters (fields by name), «Сформувати», the result table, drill-downs and
// breadcrumbs, the toolbar (expand / collapse, the variants menu, CSV / XLSX /
// PDF), the chips of the hidden filters and a parameter waiting for its
// register. The dialogs of the parameter variants are in
// `../report_variants_harness.dart`, the paper preview in
// `report_print_harness.dart`.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/features/reports/report_params.dart';
import 'package:oblik/features/reports/report_viewer_page/report_viewer_page.dart';

import '../../../harness_core/harness.dart';

export '../report_variants_harness.dart';
export 'report_print_harness.dart';

class ReportViewerHarness extends Harness {
  ReportViewerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ReportViewerHarness>(
    'звіт',
    _isViewer,
    ReportViewerHarness.new,
  );

  static bool _isViewer(Widget w) => w is ReportViewer;

  PageFrameHarness get page => first(PageFrameHarness.kind);
  String get title => page.title;
  String? get subtitle => page.subtitle;

  // The parameters: `field(name)` of `FieldLookup` (`from`, `to`,
  // `account`…).

  /// «Сформувати (Ctrl+Enter)» (the action `run`).
  ButtonHarness get runButton => button(const Key('action-run'));

  /// The result (the table of the current level).
  ReportTableHarness get table => first(ReportTableHarness.kind);

  /// Whether a result is shown.
  bool get hasResult => has(ReportTableHarness.kind);

  /// The server notices above the result (`ServerNotices`).
  List<String> get notices {
    final n = byKey(ServerNoticesHarness.kind, const Key('report-notices'));
    return n.exists ? n.messages : const [];
  }

  /// The breadcrumbs of the drill-downs (the last one is the current level).
  WidgetHarness get breadcrumbs =>
      byKey(WidgetHarness.kind, const Key('report-breadcrumbs'));

  /// Goes back to breadcrumb [index] (0 is the report itself).
  Future<void> backTo(int index) =>
      byKey(ButtonHarness.kind, Key('crumb-$index')).tap();

  /// Backspace: one level back from a drill-down.
  Future<void> back() => keys.press(LogicalKeyboardKey.backspace);

  /// Ctrl+Enter: forms the report.
  Future<void> generate() => keys.submit();

  /// A click on «Сформувати».
  Future<void> run() => runButton.tap();

  /// The menu of a cell (right button): «Розшифрувати», «Відкрити
  /// документ», «Копіювати».
  Future<DrillMenuDialogHarness> openCellMenu(int row, String column) async {
    await table.cell(row, column).rightClick();
    return screen.byKey(
      DrillMenuDialogHarness.kind,
      const Key('report-cell-menu'),
    );
  }

  ToolbarIconButtonHarness get favouriteButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('report-favourite'));

  /// The labels (or tooltips) of the bar's buttons, in order.
  List<String> get barLabels => page.actionLabels;

  /// «Сховати параметри» / «Показати параметри».
  ToolbarIconButtonHarness get paramsToggle =>
      byKey(ToolbarIconButtonHarness.kind, const Key('report-params-toggle'));

  /// Whether the form of the parameters is shown (the toggle offers to hide
  /// it).
  bool get paramsShown => paramsToggle.tooltip == 'Сховати параметри';

  /// «⋮» in the bar of a phone, with the rest of the buttons.
  ToolbarIconButtonHarness get moreButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('report-more'));

  /// Opens «⋮» in the bar of a phone.
  Future<MenuHarness> openMore() async {
    await moreButton.tap();
    return MenuHarness(tester);
  }

  /// A button a module adds to the bar (`report-<id>`).
  ToolbarIconButtonHarness moduleButton(String id) =>
      byKey(ToolbarIconButtonHarness.kind, Key('report-$id'));

  /// «Налаштувати…» of a saved variant of the report builder.
  ToolbarIconButtonHarness get configureButton => moduleButton('configure');

  // ---- the toolbar ----------------------------------------------------

  ButtonHarness get expandAllButton => buttonWithTooltip('Розгорнути все');
  ButtonHarness get collapseAllButton => buttonWithTooltip('Згорнути все');

  Future<void> expandAll() => expandAllButton.tap();
  Future<void> collapseAll() => collapseAllButton.tap();

  /// «CSV» (the action `exportCsv`).
  ButtonHarness get csvButton => button(const Key('action-exportCsv'));

  /// «XLSX» (the action `exportXlsx`).
  ButtonHarness get xlsxButton => button(const Key('action-exportXlsx'));

  /// «PDF»: the default action and the arrow of its menu.
  ButtonHarness get pdfButton => button(const Key('report-pdf-default'));
  ButtonHarness get pdfMenuButton => button(const Key('report-pdf-menu'));

  /// Opens the menu of «PDF» (on the screen).
  Future<MenuHarness> openPdfMenu() async {
    await pdfMenuButton.tap();
    return MenuHarness(tester);
  }

  /// «Варіанти» (a `PopupMenuButton`, key `report-variants`).
  WidgetHarness get variantsMenuButton =>
      byKey(WidgetHarness.kind, const Key('report-variants'));

  /// Opens the menu of the parameter variants (on the screen).
  Future<MenuHarness> openVariants() async {
    await variantsMenuButton.tap();
    return MenuHarness(tester);
  }

  /// Opens the variants and «Зберегти поточні параметри…».
  Future<ReportVariantSaveDialogHarness> openSaveVariant() async {
    final menu = await openVariants();
    await menu.choose(const Key('variant-save'));
    return screen.byKey(
      ReportVariantSaveDialogHarness.kind,
      const Key('variant-save-dialog'),
    );
  }

  /// Opens the variants and «Керувати варіантами…».
  Future<ManageVariantsDialogHarness> openManageVariants() async {
    final menu = await openVariants();
    await menu.choose(const Key('variant-manage'));
    return screen.byKey(
      ManageVariantsDialogHarness.kind,
      const Key('variant-manage-dialog'),
    );
  }

  /// Opens the variants and applies the variant [name].
  Future<void> applyVariant(String name) async {
    final menu = await openVariants();
    await menu.choose(Key('variant-$name'));
  }

  // ---- the parameters -------------------------------------------------

  /// The chip of the hidden filter [name] («Склад: Основний склад»).
  WidgetHarness filterChip(String name) =>
      byKey(WidgetHarness.kind, Key('report-filter-$name'));

  /// The grouping [name] while «Регістр» is empty: a read-only field with
  /// the hint [registerFirstHint] inside.
  FieldHarness waitingField(String name) => where(
    FieldHarness.kind,
    (f) => f.name == name && f.meta.hint == registerFirstHint,
    what: '«$name», що чекає регістр',
  );

  /// The paper preview on the screen, once it is open.
  ReportPrintPreviewHarness get printPreview =>
      screen.first(ReportPrintPreviewHarness.kind);
}

/// A report parameter as its `FieldEditor` sees it: the choice context it
/// passes to a picker, and a change reported by the editor (what a picker or a
/// typed value ends with).
extension ReportParamField on FieldHarness {
  /// The choice context of the field (`null` when it has none).
  ChoiceRequestBuilder? get choice => widgetAs<FieldEditor>().choice;

  /// The editor reports [value] (with its [repr]) as a committed change.
  Future<void> report(Object? value, String? repr) async {
    widgetAs<FieldEditor>().onChanged(value, repr, commit: true);
    await settle();
  }
}
