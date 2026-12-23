// Drives a checkbox list (`CheckList`), used for the roles of a user and the
// contents of a role: the checkboxes by code, which of them are checked, and
// the message above.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/users/check_list/check_list.dart';

import '../../../harness_core/harness.dart';

class CheckListHarness extends Harness {
  CheckListHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CheckListHarness>(
    'список позначок',
    _isList,
    CheckListHarness.new,
  );

  static bool _isList(Widget w) => w is CheckList;

  String get _name => widgetAs<CheckList>().name;

  /// The checkbox of item [code] (`option:<code>`).
  DsCheckboxHarness box(String code) =>
      byKey(DsCheckboxHarness.kind, Key('$_name-$code'));

  /// The labels of all checkboxes, in order.
  List<String> get labels => [
    for (final b in all(DsCheckboxHarness.kind)) b.label,
  ];

  /// The labels of the checked checkboxes.
  List<String> get checked => [
    for (final b in all(DsCheckboxHarness.kind))
      if (b.isChecked) b.label,
  ];

  /// The message above the checkboxes («Виберіть ролі…»), or `null` if there is
  /// none.
  String? get error {
    final e = byKey(WidgetHarness.kind, Key('$_name-error'));
    return e.exists ? e.text : null;
  }
}
