// Harness of «Таблиця даних платника ПДВ» (`VatDataTableView`): the kind of
// code, the code field, «Додати», «Записати (Ctrl+S)», the state line and
// the grid of codes.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/vat/vat_page/vat_data_table_view.dart';

import '../../../harness_core/harness.dart';

class VatDataTableViewHarness extends Harness {
  VatDataTableViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VatDataTableViewHarness>(
    'таблиця даних платника ПДВ',
    _isView,
    VatDataTableViewHarness.new,
  );

  static bool _isView(Widget w) => w is VatDataTableView;

  /// УКТЗЕД / КВЕД.
  AppSegmentedHarness get kindSwitch => first(AppSegmentedHarness.kind);

  /// «Код» of the new entry (Enter adds it).
  FieldHarness get codeField => field('code');

  /// «Додати» and «Записати (Ctrl+S)»: actions of the view's `ActionHost`.
  ButtonHarness get addButton => button(const Key('action-add'));
  ButtonHarness get saveButton => button(const Key('action-save'));

  /// «Є незаписані зміни» / «Записано …» / «Таблицю ще не подавали».
  String get stateLine =>
      byKey(WidgetHarness.kind, const Key('data-table-state')).value;

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// «Вилучити (Del)» in the row of the code [code] of [kind] (wire:
  /// `UKTZED`, `KVED`).
  ToolbarIconButtonHarness removeButton(String kind, String code) => byKey(
    ToolbarIconButtonHarness.kind,
    Key('data-table-remove-$kind-$code'),
  );

  /// Chooses the kind of code [label] (УКТЗЕД / КВЕД).
  Future<void> chooseKind(String label) => kindSwitch.select(label);

  /// Types [code] and presses Enter in the code field.
  Future<void> addCode(String code) => codeField.commitText(code);
}
