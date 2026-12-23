import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives the dialog of `showUnsavedChangesDialog` («Закрити документ?»); its
/// keys are `<prefix>-dialog`, `-stay`, `-discard`, `-save`.
class UnsavedChangesDialogHarness extends AppDialogHarness {
  UnsavedChangesDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UnsavedChangesDialogHarness>(
    'питання «Закрити без запису?»',
    _isUnsaved,
    UnsavedChangesDialogHarness.new,
  );

  static bool _isUnsaved(Widget w) => w is AppDialog;

  String get prefix {
    final k = key;
    if (k is ValueKey<String> && k.value.endsWith('-dialog')) {
      return k.value.substring(0, k.value.length - '-dialog'.length);
    }
    return 'unsaved';
  }

  /// «Продовжити редагування».
  ButtonHarness get stayButton =>
      screen.byKey(ButtonHarness.kind, Key('$prefix-stay'));

  /// «Закрити без запису».
  ButtonHarness get discardButton =>
      screen.byKey(ButtonHarness.kind, Key('$prefix-discard'));

  /// «Записати і закрити» (absent when saving is not possible).
  ButtonHarness get saveButton =>
      screen.byKey(ButtonHarness.kind, Key('$prefix-save'));

  Future<void> stay() => stayButton.tap();
  Future<void> discard() => discardButton.tap();
  Future<void> saveAndClose() => saveButton.tap();
}
