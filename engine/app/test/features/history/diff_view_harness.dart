// Harness of `DiffView`: the fields «Було / Стало», the changed rows of
// the tables, the totals and «Вміст не змінено».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/history/diff_view.dart';

import '../../harness_core/harness.dart';

class DiffViewHarness extends Harness {
  DiffViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DiffViewHarness>(
    'порівняння версій',
    _isDiff,
    DiffViewHarness.new,
  );

  static bool _isDiff(Widget w) => w is DiffView;

  /// «Реквізити»: the table of the changed fields (`diff-fields`).
  WidgetHarness get fields =>
      byKey(WidgetHarness.kind, const Key('diff-fields'));

  /// «Підсумки» (`diff-totals`).
  WidgetHarness get totals =>
      byKey(WidgetHarness.kind, const Key('diff-totals'));

  /// «Було: … Стало: …» above the changes.
  WidgetHarness get sides => byKey(WidgetHarness.kind, const Key('diff-sides'));

  /// «Вміст не змінено…» / «Відмінностей немає».
  WidgetHarness get unchanged =>
      byKey(WidgetHarness.kind, const Key('diff-unchanged'));

  /// The heading of the changes to table [table] («Товари: додано 1…»).
  WidgetHarness tableHeading(String table) =>
      byKey(WidgetHarness.kind, Key('diff-table-$table'));

  /// The row [number] of a table that was [change]d (`added`, `removed`,
  /// `changed`).
  WidgetHarness row(String change, int number) =>
      byKey(WidgetHarness.kind, Key('diff-row-$change-$number'));
}
