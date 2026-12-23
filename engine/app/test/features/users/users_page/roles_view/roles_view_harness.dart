// Drives the «Ролі» tab (`RolesView`): the list of the database's roles and its
// commands (Ins, F9, F2, Del, «Історія змін», «Показати позначені на
// вилучення»).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/users/users_page/roles_view/roles_view.dart';

import '../../../../harness_core/harness.dart';

class RolesViewHarness extends Harness {
  RolesViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RolesViewHarness>(
    'ролі',
    _isView,
    RolesViewHarness.new,
  );

  static bool _isView(Widget w) => w is RolesView;

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  DenseTableHarness get table => list.table;

  ButtonHarness get createButton => list.action('create');
  ButtonHarness get copyButton => list.action('copy');
  ButtonHarness get openButton => list.action('open');

  /// «Позначити на вилучення (Del)» / «Зняти позначку (Del)».
  ButtonHarness get markButton => list.action('markDeletion');

  /// «Показати позначені на вилучення».
  DsCheckboxHarness get showDeleted =>
      byKey(DsCheckboxHarness.kind, const Key('roles-show-deleted'));

  /// A click on the row of the role [name].
  Future<void> selectRole(String name) => table.rowWithText(name).select();

  /// «Позначити на вилучення?» → «Позначити на вилучення».
  ButtonHarness get markConfirmButton => screen.confirmDialog.confirmButton;
}
