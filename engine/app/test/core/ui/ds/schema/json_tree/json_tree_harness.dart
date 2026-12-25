import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `JsonTree`, a JSON value shown as a tree: what it shows now, where
/// the cursor is, what is expanded, the search over it and its keys.
class JsonTreeHarness extends Harness {
  JsonTreeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<JsonTreeHarness>(
    'дерево JSON',
    _isTree,
    JsonTreeHarness.new,
  );

  static bool _isTree(Widget w) => w is JsonTree;

  JsonTree get _tree => widgetAs<JsonTree>();
  JsonTreeState get _state => stateAs<JsonTreeState>();

  /// The tree's id (`grid:<id>`); `null` if it has no identifier.
  String? get id => _tree.id;

  /// The paths of the nodes shown now, top to bottom
  /// (`schema.properties.number`, `methods[3]`).
  List<String> get paths => [for (final r in _state.rows) r.path];

  /// The depth of each node shown now (0 for a root).
  List<int> get depths => [for (final r in _state.rows) r.depth];

  int get rowCount => _state.rows.length;

  /// The position of the row under the cursor; -1 for an empty tree.
  int get cursor => _state.cursor;

  /// The path of the node under the cursor.
  String? get currentPath => _state.current?.path;

  /// The position of the node shown with [path].
  int positionOf(String path) {
    final at = paths.indexOf(path);
    if (at < 0) {
      throw HarnessFailure(
        '$description: вузла «$path» зараз не показано. Є: ${shortList(paths)}',
      );
    }
    return at;
  }

  /// Whether the node [path] is shown now.
  bool shows(String path) => paths.contains(path);

  /// Whether the node [path] shows its nodes.
  bool isOpen(String path) => _state.isOpen(positionOf(path));

  /// The positions of the rows built now (the list is lazy).
  List<int> get builtPositions {
    final prefix = 'grid:$id/';
    return [
      for (final s in semanticsIds)
        if (s.startsWith(prefix)) int.parse(s.substring(prefix.length)),
    ]..sort();
  }

  /// The row at [position] (`grid:<id>/<position>`).
  WidgetHarness rowAt(int position) => child(
    WidgetHarness.kind,
    idFinder('grid:$id/$position'),
    'рядок №${position + 1}',
  );

  /// The row of the node [path].
  WidgetHarness row(String path) => rowAt(positionOf(path));

  /// The text of the row for [path] as it reads («title: "Номер"»).
  String rowText(String path) => row(path).text;

  /// The text pieces of the row for [path], each with the style it is drawn in.
  List<(String, TextStyle?)> rowPieces(String path) {
    // The text of the row is its last rich text (the arrow of a container
    // is a glyph, a rich text too, before it).
    final rich = row(path).last(WidgetHarness.ofType<RichText>());
    final out = <(String, TextStyle?)>[];
    void walk(InlineSpan span, TextStyle? style) {
      if (span is! TextSpan) return;
      final s = style?.merge(span.style) ?? span.style;
      if (span.text case final t? when t.isNotEmpty) out.add((t, s));
      for (final c in span.children ?? const <InlineSpan>[]) {
        walk(c, s);
      }
    }

    walk(rich.widgetAs<RichText>().text, null);
    return out;
  }

  /// The pieces of the row for [path] marked as found.
  List<String> markedIn(String path) => [
    for (final (t, s) in rowPieces(path))
      if (s?.backgroundColor != null) t,
  ];

  /// The machine-text colours of the tree's theme.
  DsSyntax get syntax => DsSyntax.of(Theme.of(element).colorScheme);

  /// The line under the tree about the node under the cursor.
  String get footer =>
      byKey(WidgetHarness.kind, const Key('json-tree-footer')).text;

  /// The search over the tree.
  DsSearchFieldHarness get search => first(DsSearchFieldHarness.kind);

  /// «3 з 17», «Знайдено: 17», «Не знайдено»; empty without a query.
  String get hitCount =>
      byKey(WidgetHarness.kind, const Key('json-tree-count')).value;

  /// The ids of the found nodes, in text order.
  List<String> get matches => _state.matches;

  ToolbarIconButtonHarness get nextButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('json-tree-next'));
  ToolbarIconButtonHarness get previousButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('json-tree-previous'));
  ToolbarIconButtonHarness get expandButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('json-tree-expand'));
  ToolbarIconButtonHarness get collapseButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('json-tree-collapse'));

  /// Types [query] into the search (the search runs immediately).
  Future<void> searchFor(String query) async {
    await search.focus();
    await search.typeWithoutPause(query);
    await settle();
  }

  /// Whether the search field has the keyboard.
  bool get searchHasFocus => _state.searchFocusNode.hasFocus;

  /// Whether the tree (not its search) has the keyboard.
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

  /// A click on the arrow of the node [path].
  Future<void> toggle(String path) async {
    final arrow = row(path).inside(
      find.byWidgetPredicate(
        (w) =>
            w is Icon &&
            (w.icon == DsIcons.chevronRight || w.icon == DsIcons.chevronDown),
      ),
    );
    if (arrow.evaluate().isEmpty) {
      throw HarnessFailure('$description: вузол «$path» не має своїх вузлів.');
    }
    await tester.tap(arrow.first);
    await settle();
  }

  /// Hovers the row of [path] (a cut value shows in full).
  Future<void> hoverRow(String path) => row(path).hover();

  /// Presses `*` (Shift+8 on the main keyboard) to expand everything under the
  /// cursor.
  Future<void> expandUnderCursor() =>
      keys.pressCharacter(LogicalKeyboardKey.digit8, '*');

  /// Presses `-` to collapse everything under the cursor.
  Future<void> collapseUnderCursor() =>
      keys.pressCharacter(LogicalKeyboardKey.minus, '-');

  /// `*` of the numeric keypad.
  Future<void> expandUnderCursorOnKeypad() =>
      keys.press(LogicalKeyboardKey.numpadMultiply);

  /// Presses Shift+Enter in the search to go to the previous hit.
  Future<void> previousMatch() => keys.shift(LogicalKeyboardKey.enter);

  /// The scroll offset of the tree.
  double get scrollOffset =>
      first(WidgetHarness.ofType<Scrollable>())
          .stateAs<ScrollableState>()
          .position
          .pixels;
}
