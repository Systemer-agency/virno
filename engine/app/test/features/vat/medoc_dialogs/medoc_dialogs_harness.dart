// Harnesses for the M.E.Doc dialogs (`medoc_dialogs.dart`): the ЄРПН state of a
// document from the receipt, the ZIP of a month's tax invoices and the import
// of suppliers' documents (the files are checked, then imported). The form
// dialogs use `showFormDialog` (found by their id); the result dialogs are
// `AppDialog` (found by their keys).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// A result of the work with M.E.Doc: the message and the table of documents.
class MedocResultDialogHarness extends AppDialogHarness {
  MedocResultDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MedocResultDialogHarness>(
    'результат M.E.Doc',
    _isDialog,
    MedocResultDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The documents table.
  SimpleTableHarness get rows => first(SimpleTableHarness.kind);

  /// «Зберегти …» (the ZIP) of the export.
  ButtonHarness get saveButton => button(const Key('medoc-export-save'));
}

/// «Перевірка вхідних ПН і РК» (`IncomingCheckDialog`): the rows of the
/// check and «Імпортувати» (Ctrl+Enter), the error of the import above them.
class IncomingCheckDialogHarness extends AppDialogHarness {
  IncomingCheckDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<IncomingCheckDialogHarness>(
    'перевірка вхідних ПН і РК',
    _isDialog,
    IncomingCheckDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// What the import does with each document.
  SimpleTableHarness get rows => first(SimpleTableHarness.kind);

  /// «Імпортувати (Ctrl+Enter)»: only when the check found documents to
  /// create; it has the focus.
  ButtonHarness get importButton => button(const Key('incoming-check-import'));

  /// The import error.
  ErrorBannerHarness get banner => first(ErrorBannerHarness.kind);
}

/// The dialogs of M.E.Doc on the screen.
extension MedocDialogs on Harness {
  /// «Стан … у ЄРПН (дані M.E.Doc)».
  FormDialogHarness get erpnRecordDialog =>
      byKey(FormDialogHarness.kind, const Key('erpn-record-dialog'));

  /// «ПН і РК за … для M.E.Doc (ZIP)».
  FormDialogHarness get medocExportDialog =>
      byKey(FormDialogHarness.kind, const Key('medoc-export-dialog'));

  /// «Імпорт вхідних ПН і РК: …».
  FormDialogHarness get incomingImportDialog =>
      byKey(FormDialogHarness.kind, const Key('incoming-import-dialog'));

  /// «Вивантаження для M.E.Doc».
  MedocResultDialogHarness get medocExportResult =>
      byKey(MedocResultDialogHarness.kind, const Key('medoc-export-result'));

  /// «Перевірка вхідних ПН і РК»: what the import does with the files.
  IncomingCheckDialogHarness get incomingCheck =>
      byKey(IncomingCheckDialogHarness.kind, const Key('incoming-check'));

  /// «Імпорт вхідних ПН і РК» (the result).
  MedocResultDialogHarness get incomingImportResult =>
      byKey(MedocResultDialogHarness.kind, const Key('incoming-import-result'));
}
