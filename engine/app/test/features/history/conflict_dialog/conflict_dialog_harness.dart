// Harness of `ConflictDialog` (1005 while saving): the message,
// «Порівняти», «Оновити», «Повернутися до форми».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/history/conflict_dialog/conflict_dialog.dart';

import '../../../harness_core/harness.dart';

class ConflictDialogHarness extends AppDialogHarness {
  ConflictDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ConflictDialogHarness>(
    'конфлікт версій',
    _isConflict,
    ConflictDialogHarness.new,
  );

  static bool _isConflict(Widget w) => w is ConflictDialog;

  /// The server's message (who changed it and when).
  WidgetHarness get message =>
      byKey(WidgetHarness.kind, const Key('conflict-message'));

  ButtonHarness get compareButton => button(const Key('conflict-compare'));
  ButtonHarness get reloadButton => button(const Key('conflict-reload'));
  ButtonHarness get backButton => button(const Key('conflict-back'));

  /// «Порівняти»: the compare dialog on the screen.
  Future<void> compare() => compareButton.tap();

  /// «Оновити (мої зміни буде втрачено)».
  Future<void> reload() => reloadButton.tap();

  /// «Повернутися до форми (Esc)».
  Future<void> back() => backButton.tap();
}

extension ConflictDialogLookup on Harness {
  /// The conflict dialog (`conflict-dialog`).
  ConflictDialogHarness get conflictDialog =>
      byKey(ConflictDialogHarness.kind, const Key('conflict-dialog'));
}
