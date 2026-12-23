// Harness of «Вивантаження платежів у клієнт-банк» (`BankExportDialog`):
// the account, the period, the format, the encoding of CSV and
// «Вивантажити (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/bank/bank_export_dialog/bank_export_dialog.dart';

import '../../../harness_core/harness.dart';

class BankExportDialogHarness extends AppDialogHarness {
  BankExportDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BankExportDialogHarness>(
    'вивантаження платежів у клієнт-банк',
    _isDialog,
    BankExportDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is BankExportDialog;

  /// The names of the fields the dialog shows now.
  List<String> get visibleFields => [
    for (final f in fields)
      if (f.isVisible) f.name,
  ];
}
