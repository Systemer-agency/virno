import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

/// The picker of a reference (`CatalogPickerDialog`, `DocumentPickerDialog`,
/// `AccountPickerDialog`): search, the list, the choice chips, «Показати
/// всі», «Створити».
class PickerDialogHarness extends AppDialogHarness {
  PickerDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PickerDialogHarness>(
    'вікно вибору',
    _isPicker,
    PickerDialogHarness.new,
  );

  static bool _isPicker(Widget w) =>
      w is Dialog && w.key == const Key('picker-dialog');

  /// The picker while its metadata loads.
  static bool isLoading(Harness screen) =>
      screen.keyed(const Key('picker-loading')).evaluate().isNotEmpty;

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('picker-search'));

  /// The text in the search (letters typed before the picker opened).
  String get searchText => searchField.text;

  /// Types [text] into the search and lets the list follow it.
  Future<void> search(String text) => searchField.search(text);

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// The values of [column] in the shown rows (data of all rows).
  List<String> columnTexts(String column) => table.columnTexts(column);

  /// The labels of the choice chips («Організація = …»).
  List<String> get chips => [
    for (final e in descendantsOf(element))
      if (e.widget is Chip) textsUnder(e).join(' '),
  ];

  /// The chip of the choice parameter [param].
  WidgetHarness chip(String param) =>
      byKey(WidgetHarness.kind, ValueKey('choice-chip:$param'));

  /// «Показати всі (Alt+A)», when offered.
  DsCheckboxHarness get showAllFlag =>
      byKey(DsCheckboxHarness.kind, const Key('picker-show-all'));

  bool get isShowingAll => showAllFlag.exists && showAllFlag.isChecked;

  Future<void> toggleShowAll() => showAllFlag.toggle();

  /// «Створити (Ins)» at the bottom of the picker.
  ButtonHarness get createButton =>
      byKey(ButtonHarness.kind, const Key('picker-create'));

  /// «Створити» in the empty list.
  ButtonHarness get createInEmptyButton =>
      byKey(ButtonHarness.kind, const Key('picker-create-empty'));

  /// «Обрати».
  ButtonHarness get chooseButton =>
      byKey(ButtonHarness.kind, const Key('picker-choose'));

  /// «Змінити»: the keyboard's F2 as a button, for touch.
  ButtonHarness get editButton =>
      byKey(ButtonHarness.kind, const Key('picker-edit'));

  /// Whether the line under the list is shown (the key legend for the mouse, a
  /// notice for everyone).
  bool get hasFooter =>
      byKey(WidgetHarness.kind, const Key('picker-footer')).exists;

  /// The hint (or the notice) under the list.
  String get footerText =>
      byKey(WidgetHarness.kind, const Key('picker-footer')).value;

  /// Ins in the picker: the card of a new element over it.
  Future<void> create() => keys.insertRow();

  /// Chooses the row at [position] (a double click).
  Future<void> chooseRow(int position) => table.row(position).open();

  /// Chooses the first row with a cell [text] (a double click).
  Future<void> chooseText(String text) => table.rowWithText(text).open();

  /// Enter: chooses the row under the cursor.
  Future<void> chooseSelected() => keys.enter();
}
