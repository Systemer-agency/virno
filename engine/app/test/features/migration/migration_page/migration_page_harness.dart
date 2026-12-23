// Harness of «Перенесення з BAS / 1С» (`MigrationPage`): the steps, the
// tables of each step, «Далі» / «Назад» and the dialogs of the wizard.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/migration/migration_page/migration_page.dart';

import '../../../harness_core/harness.dart';

class MigrationPageHarness extends Harness {
  MigrationPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MigrationPageHarness>(
    'перенесення з BAS / 1С',
    _isPage,
    MigrationPageHarness.new,
  );

  static bool _isPage(Widget w) => w is MigrationPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// A part of the wizard by its key (`migration-hint`, `migration-summary`,
  /// `migration-done` …).
  WidgetHarness part(String key) => byKey(WidgetHarness.kind, Key(key));

  /// «Додати файли (Ins)», «Далі (Ctrl+Enter)», «Назад»: the actions
  /// `addFiles`, `next`, `back`.
  ButtonHarness get addButton => button(const Key('action-addFiles'));
  ButtonHarness get nextButton => button(const Key('action-next'));
  ButtonHarness get backButton => button(const Key('action-back'));

  /// «Структура файлів» of step 1: the help of the sheets and columns.
  ButtonHarness get structureButton => button(const Key('action-structure'));

  /// «Додати файли».
  Future<void> addFiles() => addButton.tap();

  /// Ctrl+Enter: the next step.
  Future<void> next() => keys.submit();

  DenseTableHarness get files =>
      byKey(DenseTableHarness.kind, const Key('migration-files'));
  DenseTableHarness get sheets =>
      byKey(DenseTableHarness.kind, const Key('migration-sheets'));
  DenseTableHarness get columns =>
      byKey(DenseTableHarness.kind, const Key('migration-columns'));
  DenseTableHarness get accounts =>
      byKey(DenseTableHarness.kind, const Key('migration-accounts'));
  DenseTableHarness get errors =>
      byKey(DenseTableHarness.kind, const Key('migration-errors'));

  // ---- dialogs (in the overlay) --------------------------------------------

  /// «Застосувати» in the dialog of an ОСВ account.
  ButtonHarness get accountOkButton =>
      screen.button(const Key('migration-account-save'));

  /// «Перенести дані?».
  ConfirmDialogHarness get confirmDialog =>
      screen.byKey(ConfirmDialogHarness.kind, const Key('migration-confirm'));

  ButtonHarness get confirmOkButton =>
      screen.button(const Key('migration-confirm-ok'));

  /// «Перервати перенесення?».
  ConfirmDialogHarness get abortDialog =>
      screen.byKey(ConfirmDialogHarness.kind, const Key('migration-abort'));

  /// The dialog that picks the field for a column.
  AppDialogHarness get fieldPicker =>
      screen.byKey(AppDialogHarness.kind, const Key('migration-field-picker'));
}
