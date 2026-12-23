// Drives «Налаштування програми» (`ProgramSettingsView`): the list of settings
// by module, its search and module filter, the panel of the setting under the
// cursor, and the editor (a `FormDialog`).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/program_settings_view/program_settings_view.dart';

import '../../../../harness_core/harness.dart';

class ProgramSettingsViewHarness extends Harness {
  ProgramSettingsViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ProgramSettingsViewHarness>(
    'налаштування програми',
    _isView,
    ProgramSettingsViewHarness.new,
  );

  static bool _isView(Widget w) => w is ProgramSettingsView;

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  /// `grid:settings.program`.
  DenseTableHarness get table => list.table;

  /// «Пошук за назвою чи кодом».
  DsSearchFieldHarness get search =>
      byKey(DsSearchFieldHarness.kind, const Key('program-settings-search'));

  /// «Модуль» over the list.
  DsDropdownHarness get module =>
      byKey(DsDropdownHarness.kind, const Key('program-settings-module'));

  /// «Змінити (F2)».
  ButtonHarness get changeButton => list.action('open');

  /// «Повернути типове (Del)».
  ButtonHarness get resetButton => list.action('reset');

  /// «Лише перегляд»: the user has no right to change the settings.
  StatusBadgeHarness get readOnlyBadge =>
      byKey(StatusBadgeHarness.kind, const Key('program-settings-read-only'));

  /// The row of the setting labelled [label].
  DenseRowHarness row(String label) => table.rowWithText(label);

  /// The cell [column] («Значення», «Типове», «Межі», «Стан») of [label].
  GridCellHarness cell(String label, String column) => row(label).cell(column);

  /// The badge «Змінено …» of [label] (absent at the default).
  StatusBadgeHarness changedBadge(String label) =>
      cell(label, 'Стан').first(StatusBadgeHarness.kind);

  /// The panel under the list: the setting under the cursor.
  TitledCardHarness get panel =>
      byKey(TitledCardHarness.kind, const Key('program-setting-panel'));

  /// The description in the panel.
  String get settingDescription => panel
      .byKey(WidgetHarness.kind, const Key('program-setting-description'))
      .text;

  /// «Значення», «Типове», «Межі», «Діє», «Стан» of the panel
  /// (`status:program-setting.<id>`).
  KeyValueListHarness get facts => panel.first(KeyValueListHarness.kind);

  /// Puts the keyboard in the table (clicks row [label] if given).
  Future<void> focusRow([String? label]) async {
    if (label != null) {
      await row(label).select();
    } else {
      await table.focus();
    }
  }

  /// F2 in the table: the editor of the setting under the cursor.
  Future<FormDialogHarness> edit() async {
    await press(LogicalKeyboardKey.f2);
    return screen.first(FormDialogHarness.kind);
  }

  /// Del in the table: the question «Повернути … типове значення …?».
  Future<ConfirmDialogHarness> reset() async {
    await press(LogicalKeyboardKey.delete);
    return screen.first(ConfirmDialogHarness.kind);
  }

  /// The last snack bar.
  SnackHarness get snack => screen.first(SnackHarness.kind);
}
