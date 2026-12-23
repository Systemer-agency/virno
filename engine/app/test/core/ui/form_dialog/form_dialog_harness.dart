// Drives the dialogs of `showFormDialog` / `FormDialog`: a form of a few
// fields, «Скасувати» and the main button.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// A `FormDialog`: the title, the fields by name (`field(name)`), the
/// main button, «Скасувати», the banner of an error.
class FormDialogHarness extends AppDialogHarness {
  FormDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FormDialogHarness>(
    'діалог-форма',
    _isDialog,
    FormDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The form of the dialog.
  FormBuilderHarness get form => first(FormBuilderHarness.kind);

  /// The main button («Записати (Ctrl+Enter)»).
  ButtonHarness get saveButton => primaryButton;

  /// «Скасувати».
  ButtonHarness get cancelButton => dismissButton;

  /// The `id` of the dialog: its key is `<id>-dialog`.
  String get id {
    final k = key;
    return k is ValueKey<String> && k.value.endsWith('-dialog')
        ? k.value.substring(0, k.value.length - '-dialog'.length)
        : '';
  }

  /// The «Закрити …?» question that Esc or «Скасувати» asks when there are
  /// changes.
  UnsavedChangesDialogHarness get unsavedQuestion =>
      screen.byKey(UnsavedChangesDialogHarness.kind, Key('$id-unsaved-dialog'));

  /// The banner of an error that belongs to no field.
  ErrorBannerHarness get banner => first(ErrorBannerHarness.kind);
}
