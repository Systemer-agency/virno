// Harness of `VersionHistoryTable`: the versions of a document or a
// catalog item and their commands.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/history/version_history_table.dart';

import '../../harness_core/harness.dart';

class VersionHistoryTableHarness extends Harness {
  VersionHistoryTableHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VersionHistoryTableHarness>(
    'історія версій',
    _isTable,
    VersionHistoryTableHarness.new,
  );

  static bool _isTable(Widget w) => w is VersionHistoryTable;

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// The actions of the table: `open`, `compareCurrent`, `compareTwo`,
  /// `restore`, `journal`.
  ButtonHarness get openButton => button(const Key('action-open'));
  ButtonHarness get compareCurrentButton =>
      button(const Key('action-compareCurrent'));
  ButtonHarness get compareTwoButton => button(const Key('action-compareTwo'));
  ButtonHarness get restoreButton => button(const Key('action-restore'));
  ButtonHarness get journalButton => button(const Key('action-journal'));

  /// «Приховати перепроведення без змін».
  DsCheckboxHarness get hideUnchanged =>
      byKey(DsCheckboxHarness.kind, const Key('versions-hide-unchanged'));

  /// A click on the first version with a cell [text] (the author, the
  /// changes).
  Future<void> selectVersion(String text) async {
    final version = table.rowWithText(text);
    await version.ensureVisible();
    await version.select();
  }

  /// «Порівняти з поточною»: the compare dialog on the screen.
  Future<void> compareWithCurrent() => compareCurrentButton.tap();

  /// «Відновити цю версію…»: the confirmation on the screen.
  Future<void> restore() => restoreButton.tap();
}
