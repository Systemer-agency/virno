// Drives «Особова справа» (`PersonalFilePage`): the employee list, the tabs of
// the file, the person's tables and the row dialog (`showCatalogRowDialog`)
// they open.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/hr/personal_file_page/personal_file_page.dart';

import '../../../harness_core/harness.dart';
import 'catalog_row_dialog/catalog_row_dialog_harness.dart';

export 'catalog_row_dialog/catalog_row_dialog_harness.dart';

class PersonalFilePageHarness extends Harness {
  PersonalFilePageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PersonalFilePageHarness>(
    'особова справа',
    _isPage,
    PersonalFilePageHarness.new,
  );

  static bool _isPage(Widget w) => w is PersonalFilePage;

  PageFrameHarness get page => first(PageFrameHarness.kind);
  String get title => page.title;

  // ---- the list of the employees -----------------------------------------

  DenseTableHarness get employees =>
      byKey(DenseTableHarness.kind, const Key('personal-file-employees'));

  /// «Працюють / Усі».
  AppSegmentedHarness get workingFilter =>
      byKey(AppSegmentedHarness.kind, const Key('personal-file-working'));

  /// A click on the employee [name] in the list.
  Future<void> selectEmployee(String name) =>
      employees.rowWithText(name).select();

  // ---- the file -------------------------------------------------------------

  /// The tab [name] (`general`, `history`, `vacations`, `time`,
  /// `military`, `print` …).
  WidgetHarness tab(String name) =>
      byKey(WidgetHarness.kind, Key('personal-file-tab-$name'));

  Future<void> showTab(String name) => tab(name).tap();

  /// The file's «На дату»: at the end of the tab strip, or above the tabs on a
  /// phone.
  FieldHarness get dateField => field('date');

  /// The commands of the title bar: «Історія змін», «Кадровий журнал»,
  /// «Картка працівника».
  ActionButtonsHarness get actions => first(ActionButtonsHarness.kind);

  /// The icon «Оновити» of the title bar.
  ButtonHarness get refreshButton => button(const Key('personal-file-refresh'));

  /// «Оформити відпустку».
  ButtonHarness get newVacationButton =>
      button(const Key('action-newVacation'));

  /// «Додати зміну» of the person's table [table].
  ButtonHarness addRowButton(String table) => byKey(
    ActionButtonsHarness.kind,
    Key('personal-file-add-$table'),
  ).action('add');

  /// The person's table [table] (`military`, `tenure`).
  DenseTableHarness personTable(String table) =>
      byKey(DenseTableHarness.kind, Key('personal-file-$table-table'));

  /// «Друк (Ctrl+P)» of the card П-2.
  ButtonHarness get printP2Button => button(const Key('action-printCard'));

  /// The row dialog of the table [table] (it lives in the overlay).
  CatalogRowDialogHarness rowDialog(String table) =>
      screen.byKey(CatalogRowDialogHarness.kind, Key('hr-row-$table-dialog'));
}
