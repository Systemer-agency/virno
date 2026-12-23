// Drives the dialogs of a report's parameter variants (`report_variants.dart`):
// «Зберегти варіант параметрів» and «Збережені варіанти».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../harness_core/harness.dart';

/// «Зберегти варіант параметрів».
class ReportVariantSaveDialogHarness extends AppDialogHarness {
  ReportVariantSaveDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ReportVariantSaveDialogHarness>(
    'збереження варіанта',
    _isDialog,
    ReportVariantSaveDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Назва варіанта».
  FieldHarness get nameField => field('name');

  /// «Зберегти також період звіту».
  DsCheckboxHarness get intervalBox => field('withInterval').checkbox;

  /// «Зберегти» / «Замінити».
  ButtonHarness get saveButton => button(const Key('variant-save-confirm'));

  Future<void> toggleInterval() => intervalBox.tap();
  Future<void> save() => saveButton.tap();
}

/// «Збережені варіанти»: the rows and their commands.
class ManageVariantsDialogHarness extends AppDialogHarness {
  ManageVariantsDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ManageVariantsDialogHarness>(
    'збережені варіанти',
    _isDialog,
    ManageVariantsDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  ButtonHarness deleteButton(String name) =>
      button(Key('variant-delete-$name'));

  Future<void> delete(String name) => deleteButton(name).tap();
}
