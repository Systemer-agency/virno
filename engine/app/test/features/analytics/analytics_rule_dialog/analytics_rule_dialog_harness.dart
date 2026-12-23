// Harness of the dialog that sets an analytics type's rule from a date
// (`AnalyticsRuleDialog`, a `FormDialog`): «Діє з», «Увімкнено», «Типове
// значення», «Похідний від об'єкта витрат» and the presence on every account of
// the ceiling, by its group.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/analytics/analytics_rule_dialog/analytics_rule_dialog.dart';

import '../../../harness_core/harness.dart';

class AnalyticsRuleDialogHarness extends FormDialogHarness {
  AnalyticsRuleDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AnalyticsRuleDialogHarness>(
    'правило виду аналітики з дати',
    _isDialog,
    AnalyticsRuleDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AnalyticsRuleDialog;

  /// «Діє з».
  FieldHarness get validFrom => field(AnalyticsRuleFields.validFrom);

  /// «Увімкнено».
  FieldHarness get enabled => field(AnalyticsRuleFields.enabled);

  /// «Типове значення».
  FieldHarness get defaultValue => field(AnalyticsRuleFields.defaultValue);

  /// «Похідний від об'єкта витрат».
  FieldHarness get derived => field(AnalyticsRuleFields.derivedFromCostObject);

  /// The presence of the type on [account].
  FieldHarness account(String account) =>
      field(AnalyticsRuleFields.account(account));

  /// The names of the fields of the dialog, in order.
  List<String> get fieldNames => [for (final f in form.fields) f.name];

  /// Whether the dialog has the field [name].
  bool hasField(String name) =>
      form.fields.any((f) => f.name == name && f.exists);
}
