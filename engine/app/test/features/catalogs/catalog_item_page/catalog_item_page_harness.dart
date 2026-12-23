// Harness of the card of a catalog item (`CatalogItemForm`, also in a
// dialog over a picker) and of its table parts (`CatalogTablesPanel`).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/page_frame/page_frame.dart';
import 'package:oblik/features/catalogs/catalog_item_page/catalog_item_page.dart';
import 'package:oblik/features/catalogs/catalog_item_page/catalog_tables.dart';

import '../../../harness_core/harness.dart';

class CatalogItemHarness extends Harness {
  CatalogItemHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogItemHarness>(
    'картка довідника',
    _isItem,
    CatalogItemHarness.new,
  );

  static bool _isItem(Widget w) => w is CatalogItemForm;

  PageFrameHarness get page => first(PageFrameHarness.kind);
  String get title => page.title;

  /// The card has unsaved changes (« *» after the title).
  bool get isDirty => title.endsWith(' *');

  /// The banner of a failed save or check over the fields
  /// (`FormErrorNote`: the counter, «Наступна помилка»).
  FormErrorNoteHarness get errorBanner => first(FormErrorNoteHarness.kind);

  /// F8 / Shift+F8 go to the next / previous place of the save errors.
  Future<void> nextError() => press(LogicalKeyboardKey.f8);
  Future<void> previousError() => shift(LogicalKeyboardKey.f8);

  /// «Код» and «Назва» (also `field('code')`, `field('name')`).
  FieldHarness get code => field('code');
  FieldHarness get name => field('name');

  /// «Записати і закрити ▾»: the main part
  /// `action-saveAndClose` saves and closes, the menu has «Записати».
  SplitButtonHarness get saveSplit => where(
    SplitButtonHarness.kind,
    (b) => b.mainKey == const Key('action-saveAndClose'),
    what: '«Записати і закрити ▾»',
  );

  /// The main part of «Записати і закрити ▾» (`action-saveAndClose`).
  ButtonHarness get saveAndCloseButton =>
      byKey(ButtonHarness.kind, const Key('action-saveAndClose'));

  /// Opens the menu of «Записати і закрити ▾» and returns its «Записати» entry,
  /// the model's `EDIT` (`action-edit`).
  Future<ButtonHarness> saveEntry() async =>
      (await saveSplit.openMenu()).item(const Key('action-edit'));

  /// «Записати і закрити ▾» → «Записати».
  Future<void> saveFromMenu() async => (await saveEntry()).tap();

  /// «Курси валют» on the card of a currency (`action-currency.rates`).
  ButtonHarness get ratesButton =>
      byKey(ButtonHarness.kind, const Key('action-currency.rates'));

  /// The button of the card's command `id` (`action-<id>`): a command a module
  /// gives the type («Створити бак» of the vehicle card).
  ButtonHarness commandButton(String id) =>
      byKey(ButtonHarness.kind, Key('action-$id'));

  /// The card's button labels, in order (from the first button bar on the
  /// screen; the card page has one).
  List<String> get toolbarLabels =>
      screen.first(ActionButtonsHarness.kind).labels;

  /// «←» «Назад» of the page (`PageFrame.backKey`): the card closes.
  ToolbarIconButtonHarness get closeButton =>
      byKey(ToolbarIconButtonHarness.kind, PageFrame.backKey);
  ToolbarIconButtonHarness get historyButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('catalog-history-button'));
  SplitButtonHarness get printButton =>
      byKey(SplitButtonHarness.kind, const Key('catalog-print'));

  /// The strip over the fields of a card the user may only view: the
  /// reason of the server (`fieldStates[""]`).
  NoticeBannerHarness get readOnlyNote =>
      byKey(NoticeBannerHarness.kind, const Key('catalog-read-only-note'));

  /// The table parts under the fields.
  CatalogTablesHarness get tables => first(CatalogTablesHarness.kind);

  /// Ctrl+S.
  Future<void> save() => keys.save();

  /// Ctrl+Enter: save and close.
  Future<void> saveAndClose() => keys.submit();

  /// Esc.
  Future<void> close() => keys.escape();

  /// Ctrl+H: the history of the item.
  Future<void> openHistory() => keys.history();

  // ---- what the card was opened with ---------------------------------

  CatalogItemForm get _form => widgetAs<CatalogItemForm>();

  /// The catalog type of the card.
  CatalogTypeMeta get meta => _form.meta;

  /// The values the card was opened with (a new contract of a
  /// counterparty).
  Map<String, String> get prefill => _form.prefill;

  /// Whether the keyboard focus is on a yes/no field of the card.
  bool get focusOnCheckbox =>
      all(DsCheckboxHarness.kind).any((c) => c.hasFocus);
}

/// `CatalogTablesPanel`: the tabs of the table parts, the row buttons and
/// the grid of the table shown.
class CatalogTablesHarness extends Harness {
  CatalogTablesHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogTablesHarness>(
    'табличні частини картки',
    _isPanel,
    CatalogTablesHarness.new,
  );

  static bool _isPanel(Widget w) => w is CatalogTablesPanel;

  AppTabBarHarness get tabs => first(AppTabBarHarness.kind);

  /// The tab of the table [name] («Матеріали (1)»).
  WidgetHarness tab(String name) =>
      byKey(WidgetHarness.kind, Key('catalog-table-tab-$name'));

  Future<void> show(String name) => tab(name).tap();

  /// The grid of the table shown.
  TableSectionGridHarness get grid => first(TableSectionGridHarness.kind);

  ToolbarIconButtonHarness get addRowButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('catalog-row-add'));
  ToolbarIconButtonHarness get removeRowButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('catalog-row-remove'));
}
