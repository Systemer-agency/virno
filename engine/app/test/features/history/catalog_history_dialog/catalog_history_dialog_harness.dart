// Harness of `CatalogHistoryDialog`: «Історія змін» of a catalog item, and
// of a saved version of the item opened from it (`CatalogVersionDialog`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/history/catalog_history_dialog/catalog_history_dialog.dart';

import '../../../harness_core/harness.dart';
import '../diff_view_harness.dart';
import '../version_history_table_harness.dart';

class CatalogHistoryDialogHarness extends AppDialogHarness {
  CatalogHistoryDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogHistoryDialogHarness>(
    'історія елемента довідника',
    _isHistory,
    CatalogHistoryDialogHarness.new,
  );

  static bool _isHistory(Widget w) => w is CatalogHistoryDialog;

  VersionHistoryTableHarness get versions =>
      first(VersionHistoryTableHarness.kind);
}

/// A saved version of a catalog item, read-only (`catalog-version`): the
/// tabs «Вміст» and «Що змінилося».
class CatalogVersionDialogHarness extends AppDialogHarness {
  CatalogVersionDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogVersionDialogHarness>(
    'версія елемента довідника',
    _isVersion,
    CatalogVersionDialogHarness.new,
  );

  static bool _isVersion(Widget w) => w is CatalogVersionDialog;

  AppTabBarHarness get tabs => first(AppTabBarHarness.kind);

  /// The diff of «Що змінилося».
  DiffViewHarness get diff => first(DiffViewHarness.kind);
}
