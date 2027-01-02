// Harness of a catalog list (`CatalogListView`, the body of `CatalogListPage`):
// search, create, open, the «Позначені на вилучення» filter, «Завантажити ще»
// and the sort arrows of the header.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/catalogs/catalog_list_page/catalog_list_page.dart';

import '../../../harness_core/harness.dart';

class CatalogListHarness extends Harness {
  CatalogListHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogListHarness>(
    'список довідника',
    _isList,
    CatalogListHarness.new,
  );

  static bool _isList(Widget w) => w is CatalogListView;

  PageFrameHarness get page => first(PageFrameHarness.kind);
  String get title => page.title;

  DenseTableHarness get table => first(DenseTableHarness.kind);

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('catalog-search'));

  /// «Створити (Ins)»: the model's `CREATE` (`action-create`).
  ButtonHarness get createButton =>
      byKey(ButtonHarness.kind, const Key('action-create'));

  /// The command [id] of the list that has a button (`action-<id>`): `copy`…
  ButtonHarness action(String id) =>
      byKey(ButtonHarness.kind, Key('action-$id'));

  /// «⋮» of the list: the commands without a button, the red ones among them.
  ActionMoreButtonHarness get more => first(ActionMoreButtonHarness.kind);

  Future<void> search(String text) => searchField.search(text);

  /// Ins in the list: a new element.
  Future<void> create() => table.insert();

  /// Double click on the first row with a cell [text].
  Future<void> open(String text) => table.rowWithText(text).open();

  /// Presses Del on the selected row and returns the confirmation of the
  /// deletion mark (the question of the model's `MARK_DELETION`).
  Future<ConfirmDialogHarness> markSelected() async {
    await table.deleteSelected();
    return screen.confirmDialog;
  }

  // ---- filter, footer and sorting ------------------------------------

  /// «Позначені на вилучення»: the only check box over the list.
  DsCheckboxHarness get deletedFilter => first(DsCheckboxHarness.kind);

  /// Shows (or hides) the items marked for deletion.
  Future<void> toggleDeleted() => deletedFilter.toggle();

  /// «Завантажити ще (показано N з M)»: the footer of the table.
  ButtonHarness get loadMoreButton => child(
    ButtonHarness.kind,
    ComputedFinder(() {
      if (!table.exists) return const [];
      final footer = table.widgetAs<DenseTable<Object?>>().footer;
      return footer == null ? const [] : find.byWidget(footer).evaluate();
    }, '«Завантажити ще»'),
    '«Завантажити ще»',
  );

  /// The ids of the items the list last marked «just changed», even after the
  /// mark has faded; empty if there are none yet.
  List<String> get lastMarkedIds => [
    for (final k in table.stateAs<DenseTableState<Object?>>().lastMarkedKeys)
      '$k',
  ];

  /// The id of the item under the cursor.
  String? get selectedId =>
      table.stateAs<DenseTableState<CatalogItem>>().selectedRow?.id;

  /// Whether the line under the header says the rows are being read again.
  bool get reloading => table.reloading;

  /// Whether the table itself (not a widget inside it) has the keyboard
  /// focus: ↓ and Enter go to the list.
  bool get tableHasPrimaryFocus =>
      table.stateAs<DenseTableState<Object?>>().focusNode.hasPrimaryFocus;

  /// Clicks the header label of [column] (ascending → descending → none).
  Future<void> sortBy(String column) => table.sortBy(column);

  /// How many sort arrows of [ascending] (↑) or descending (↓) the header
  /// shows.
  int sortArrows({required bool ascending}) =>
      all(WidgetHarness.ofType<GridSortArrow>())
          .where((a) => a.widgetAs<GridSortArrow>().ascending == ascending)
          .length;
}
