// Drives `VersionCompareDialog` (the diff tabs) and the «Відновити цю версію…»
// confirmation.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/history/compare_dialog/compare_dialog.dart';

import '../../../harness_core/harness.dart';
import '../diff_view_harness.dart';

class VersionCompareDialogHarness extends AppDialogHarness {
  VersionCompareDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VersionCompareDialogHarness>(
    'порівняння',
    _isCompare,
    VersionCompareDialogHarness.new,
  );

  static bool _isCompare(Widget w) => w is VersionCompareDialog;

  /// The tabs (two comparisons of a conflict).
  AppTabBarHarness get tabs => first(AppTabBarHarness.kind);

  /// The tab with [key] (`conflict-theirs`, `conflict-mine`).
  WidgetHarness tab(Key key) => byKey(WidgetHarness.kind, key);

  /// «Що змінив(-ла) …» of a conflict.
  Future<void> showTheirs() => tab(const Key('conflict-theirs')).tap();

  /// «Мої незаписані зміни» of a conflict.
  Future<void> showMine() => tab(const Key('conflict-mine')).tap();

  /// The diff shown.
  DiffViewHarness get diff => first(DiffViewHarness.kind);

  /// «Закрити» (`version-compare-close`).
  Future<void> closeCompare() =>
      byKey(ButtonHarness.kind, const Key('version-compare-close')).tap();
}

/// Lookups of the history dialogs on the screen.
extension HistoryDialogs on Harness {
  /// The top-most compare dialog.
  VersionCompareDialogHarness get compareDialog =>
      last(VersionCompareDialogHarness.kind);

  /// «Відновити версію?» (`restore-version-dialog`).
  ConfirmDialogHarness get restoreDialog =>
      byKey(ConfirmDialogHarness.kind, const Key('restore-version-dialog'));
}
