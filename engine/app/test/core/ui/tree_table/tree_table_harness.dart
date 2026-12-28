import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/tree_table/tree_table.dart';

import '../../../harness_core/harness.dart';

/// Harness of `TreeTable`, a tree shown as a table: the rows shown now (the
/// text of the tree column), their levels, the cursor, what is open, and its
/// keys. The table itself (cells, header, selection) is its [table].
class TreeTableHarness extends Harness {
  TreeTableHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TreeTableHarness>(
    'дерево-таблиця',
    _isTree,
    TreeTableHarness.new,
  );

  static bool _isTree(Widget w) => w is TreeTable;

  TreeTable<Object?> get _tree => widgetAs<TreeTable<Object?>>();
  TreeTableState<Object?> get _state => stateAs<TreeTableState<Object?>>();

  /// The table the tree is drawn as.
  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// The tree column text of each row shown now, top to bottom.
  List<String> get rows => [
    for (final r in _state.rows) _tree.columns.first.textOf(r.node),
  ];

  /// How many rows the tree has room for under its header (a panel at
  /// 1280×700 must show at least five of «Пов'язані документи»).
  double get rowsInView {
    final sizes = DsGridSize.of(element);
    return (size.height - sizes.header) / sizes.row;
  }

  /// The level of each row shown now (0 is a root).
  List<int> get depths => [for (final r in _state.rows) r.depth];

  /// The position of the row under the cursor (the selected row of the
  /// table).
  int get cursor => table.selectedPosition;

  /// The text of the row under the cursor.
  String get current => rows[cursor];

  /// The position of the row [text].
  int positionOf(String text) {
    final at = rows.indexOf(text);
    if (at < 0) {
      throw HarnessFailure(
        '$description: рядка «$text» зараз не показано. Є: ${shortList(rows)}',
      );
    }
    return at;
  }

  /// Whether the row [text] is shown now.
  bool shows(String text) => rows.contains(text);

  /// Whether the row [text] shows its children.
  bool isOpen(String text) => _state.rows[positionOf(text)].open;

  /// The row [text] of the table.
  DenseRowHarness row(String text) => table.row(positionOf(text));

  /// The text of the cell of [column] (its label) in the row [text].
  String cell(String text, String column) =>
      table.textAt(positionOf(text), column);

  /// The style the text of the row [text] is drawn in (the row of a
  /// document marked for deletion is struck through).
  TextStyle styleOf(String text) {
    final row = this.row(text);
    final label = row.first(WidgetHarness.ofType<Text>());
    return DefaultTextStyle.of(label.element).style
        .merge(label.widgetAs<Text>().style);
  }

  /// Whether the row [text] is struck through.
  bool isStruck(String text) =>
      styleOf(text).decoration?.contains(TextDecoration.lineThrough) ?? false;

  /// Whether the row [text] is in bold.
  bool isBold(String text) =>
      (styleOf(text).fontWeight?.value ?? 400) >= FontWeight.w600.value;

  /// Gives the tree the keyboard without a click.
  @override
  Future<void> focus() => table.focus();

  /// Whether the tree has the keyboard.
  @override
  bool get hasFocus => table.hasFocus;

  /// A click on the row [text]: the cursor and the keyboard go there.
  Future<void> select(String text) => row(text).select();

  /// A double click on the row [text].
  Future<void> open(String text) => row(text).open();

  /// A click on the arrow of the row [text].
  Future<void> toggle(String text) async {
    final arrow = row(text).inside(
      find.byWidgetPredicate(
        (w) =>
            w is Icon &&
            (w.icon == DsIcons.chevronRight || w.icon == DsIcons.chevronDown),
      ),
    );
    if (arrow.evaluate().isEmpty) {
      throw HarnessFailure('$description: рядок «$text» не має дітей.');
    }
    await tester.tap(arrow.first);
    await settle();
  }

  /// Puts the cursor on the node of [key] the way the host does (a repeat in
  /// «Пов'язані документи» goes to its first appearance); the nodes above it
  /// open.
  Future<void> reveal(Object key) async {
    _state.reveal(key);
    await settle();
  }

  /// Presses `*` (Shift+8 on the main keys), which opens everything under the
  /// cursor.
  Future<void> expandUnderCursor() =>
      keys.pressCharacter(LogicalKeyboardKey.digit8, '*');

  /// Presses `-`, which closes everything under the cursor.
  Future<void> collapseUnderCursor() =>
      keys.pressCharacter(LogicalKeyboardKey.minus, '-');
}
