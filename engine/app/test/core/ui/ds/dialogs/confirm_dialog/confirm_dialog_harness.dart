import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives the dialog of `showConfirmDialog`.
class ConfirmDialogHarness extends AppDialogHarness {
  ConfirmDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ConfirmDialogHarness>(
    'питання',
    _isConfirm,
    ConfirmDialogHarness.new,
  );

  static bool _isConfirm(Widget w) => w is ConfirmDialog;

  ConfirmDialog get _confirm {
    final e = element;
    if (e.widget is ConfirmDialog) return e.widget as ConfirmDialog;
    final c = e.findAncestorWidgetOfExactType<ConfirmDialog>();
    if (c != null) return c;
    throw HarnessFailure('$description: це не ConfirmDialog.');
  }

  String get message => _confirm.message ?? body.text;
  bool get isDestructive => _confirm.destructive;

  ButtonHarness get confirmButton => primaryButton;
  ButtonHarness get cancelButton => dismissButton;

  Future<void> cancel() => dismiss();
}
