// Drives the dialog of a «Відповідність витрат класу 8» row effective from a
// date (`CostMappingDialog`, a `FormDialog`): «Діє з», «Стаття витрат»,
// «Підрозділ (центр витрат)», «Адреса витрат» (the account and the types of
// analytics on it), «Записати» / «Припинити дію».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/closing/cost_mapping_dialog/cost_mapping_dialog.dart';

import '../../../harness_core/harness.dart';

class CostMappingDialogHarness extends FormDialogHarness {
  CostMappingDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CostMappingDialogHarness>(
    'рядок відповідності витрат класу 8',
    _isDialog,
    CostMappingDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is CostMappingDialog;

  /// «Діє з».
  FieldHarness get validFrom => field('validFrom');

  /// «Стаття витрат».
  FieldHarness get expenseItem => field('expenseItem');

  /// «Підрозділ (центр витрат)».
  FieldHarness get division => field('division');

  /// The account of «Адреса витрат» (not shown in «Припинити дію з дати»).
  FieldHarness get account => field('expense.account');

  /// The value of the type [type] of «Адреса витрат» (`user.t1`).
  FieldHarness addressValue(String type) => field('expense.analytics.$type');

  /// Whether the dialog has the field [name].
  bool hasField(String name) =>
      form.fields.any((f) => f.name == name && f.exists);

  /// Types [text] into the reference field [name] and chooses [title] from
  /// the list under it.
  Future<void> chooseRef(String name, String text, String title) async {
    await field(name).enterText(text);
    await awaitRefSuggest();
    await refSuggest(name).clickRow(title);
  }
}
