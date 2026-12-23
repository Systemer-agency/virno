// Drives the list of reports (`ReportListPage`, «Звіти»): the search, the chips
// «Обране» / «Показати всі», the stars and the table of reports.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/reports/report_list_page/report_list_page.dart';

import '../../../harness_core/harness.dart';

class ReportListPageHarness extends Harness {
  ReportListPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ReportListPageHarness>(
    'список звітів',
    _isPage,
    ReportListPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ReportListPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('report-search'));

  /// Types [query] into «Пошук звіту» (the list filters as you type).
  Future<void> search(String query) => searchField.enterText(query);

  /// The table of the reports.
  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// The row of report [label] (rows have no individual keys).
  DenseRowHarness row(String label) => table.rowWithText(label);

  /// The column «Звіт», in the order of the rows.
  List<String> get rowLabels => table.columnTexts('Звіт');

  /// The column «Розділ», in the order of the rows.
  List<String> get rowGroups => table.columnTexts('Розділ');

  /// The labels of the bar's buttons, in order.
  List<String> get barLabels => page.actionLabels;

  /// The on-screen top of the row of report [label].
  double rowTop(String label) => row(label).rect.top;

  /// The star of the report [code] (`fav-<code>`).
  WidgetHarness star(String code) =>
      byKey(WidgetHarness.kind, Key('fav-$code'));

  /// A click on the star. The rows also listen for double taps, so a single
  /// tap is resolved after the double-tap timeout.
  Future<void> toggleStar(String code) async {
    await tester.tap(star(code).root);
    await tester.pump(const Duration(milliseconds: 500));
    await settle();
  }

  /// «Обране (n)».
  DsCheckboxHarness get onlyFavourites =>
      byKey(DsCheckboxHarness.kind, const Key('report-only-favourites'));

  /// «Конструктор звітів».
  ButtonHarness get builderButton => button(const Key('action-openBuilder'));

  /// «Показати всі (+n)», when some reports are hidden.
  DsCheckboxHarness get showAll =>
      byKey(DsCheckboxHarness.kind, const Key('report-show-all'));
}
