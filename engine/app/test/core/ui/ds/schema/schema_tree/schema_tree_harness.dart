import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/api_schema.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `SchemaTree`, a JSON Schema shown as a tree of fields: what it shows
/// now, where the cursor is, which fields are expanded, and its keys.
class SchemaTreeHarness extends Harness {
  SchemaTreeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SchemaTreeHarness>(
    'дерево схеми',
    _isTree,
    SchemaTreeHarness.new,
  );

  static bool _isTree(Widget w) => w is SchemaTree;

  SchemaTree get _tree => widgetAs<SchemaTree>();
  SchemaTreeState get _state => stateAs<SchemaTreeState>();

  /// The tree's id (`grid:<id>`); `null` if the tree has no identifier.
  String? get id => _tree.id;

  /// The fields shown now, top to bottom.
  List<SchemaNode> get nodes => [for (final r in _state.rows) r.node];

  /// The paths of the fields shown now (`header.counterparty`).
  List<String> get paths => [for (final n in nodes) n.path];

  /// The names of the fields shown now.
  List<String> get names => [for (final n in nodes) n.name];

  /// The names of the roots, open or not.
  List<String> get rootNames => [
    for (final r in _state.rows)
      if (r.depth == 0) r.node.name,
  ];

  /// The depth of each field shown now (0 for a root).
  List<int> get depths => [for (final r in _state.rows) r.depth];

  int get rowCount => _state.rows.length;

  /// The position of the row under the cursor; -1 for an empty tree.
  int get cursor => _state.cursor;

  /// The path of the field under the cursor.
  String? get currentPath => _state.current?.path;

  /// The position of the first field shown with [path].
  int positionOf(String path) {
    final at = paths.indexOf(path);
    if (at < 0) {
      throw HarnessFailure(
        '$description: поля «$path» зараз не показано. Є: ${shortList(paths)}',
      );
    }
    return at;
  }

  /// Whether the field [path] shows its own fields.
  bool isOpen(String path) => _state.isOpen(positionOf(path));

  /// The row at [position] (`grid:<id>/<position>`; a tree without an id
  /// has no locator for its rows).
  WidgetHarness rowAt(int position) => child(
    WidgetHarness.kind,
    idFinder('grid:$id/$position'),
    'рядок №${position + 1}',
  );

  /// The row of the field [path].
  WidgetHarness row(String path) => rowAt(positionOf(path));

  /// The marks of the field [path] («обов'язкове», «рахує сервер»).
  List<String> marksOf(String path) => [
    for (final p in row(path).all(StatusPillHarness.kind)) p.label,
  ];

  /// The line under the tree about the field under the cursor.
  String get footer => texts.last;

  /// Whether the tree has the keyboard.
  @override
  bool get hasFocus => exists && _state.focusNode.hasFocus;

  /// Moves the keyboard to the tree without a click.
  @override
  Future<void> focus() async {
    _state.focusNode.requestFocus();
    await settle();
  }

  /// A click on the row of [path]: the cursor and the keyboard go there.
  Future<void> select(String path) => row(path).tap();

  /// A click on the arrow of the field [path].
  Future<void> toggle(String path) async {
    final arrow = row(path).inside(
      find.byWidgetPredicate(
        (w) =>
            w is Icon &&
            (w.icon == DsIcons.chevronRight || w.icon == DsIcons.chevronDown),
      ),
    );
    if (arrow.evaluate().isEmpty) {
      throw HarnessFailure('$description: поле «$path» не має своїх полів.');
    }
    await tester.tap(arrow.first);
    await settle();
  }

  /// A click on «Відкрити: …» of the field [path].
  Future<void> openLink(String path) async {
    await tester.tap(row(path).inside(find.textContaining('Відкрити: ')).first);
    await settle();
  }

  /// Presses `*` on the numeric keypad to expand everything under the cursor.
  Future<void> expandUnderCursor() =>
      keys.press(LogicalKeyboardKey.numpadMultiply);

  /// Expands every field in the tree.
  Future<void> expandAll() async {
    _state.expandAll();
    await settle();
  }

  /// Presses Ctrl+C to copy the path of the field under the cursor.
  Future<void> copyPath() => keys.ctrl(LogicalKeyboardKey.keyC);

  /// Whether the tree stacks a row (the description under the name): a
  /// narrow tree has no header row.
  bool get isStacked => !hasText('Назва, опис і правила');
}
