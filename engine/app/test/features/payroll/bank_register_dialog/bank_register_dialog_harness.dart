// Drives «Реєстр зарплатного проєкту для банку» (`BankRegisterDialog`): the
// file encoding, «Вивантажити (Ctrl+Enter)» and the banner with the server's
// rejection.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/payroll/bank_register_dialog/bank_register_dialog.dart';

import '../../../harness_core/harness.dart';

class BankRegisterDialogHarness extends FormDialogHarness {
  BankRegisterDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BankRegisterDialogHarness>(
    'реєстр зарплатного проєкту для банку',
    _isDialog,
    BankRegisterDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is BankRegisterDialog;

  /// The names of the fields the dialog currently shows.
  List<String> get visibleFields => [
    for (final f in fields)
      if (f.isVisible) f.name,
  ];
}
