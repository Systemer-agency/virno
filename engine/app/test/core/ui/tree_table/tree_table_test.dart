// Tests `TreeTable` («Дерево-таблиця»), a tree shown as a table: which rows are
// open at first, the keys of a tree without a mouse, Enter passed to the host,
// and the cursor that follows its node.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/tree_table/tree_table.dart';

import '../ds/gallery_harness.dart';
import 'tree_table_harness.dart';

class _Node {
  const _Node(this.name, [this.children = const []]);

  final String name;
  final List<_Node> children;
}

// Рахунок
//   Реалізація
//     Податкова накладна
//   Оплата
// Повернення (a second root)
const _tree = [
  _Node('Рахунок', [
    _Node('Реалізація', [_Node('Податкова накладна')]),
    _Node('Оплата'),
  ]),
  _Node('Повернення'),
];

Future<TreeTableHarness> _pump(
  WidgetTester tester, {
  List<_Node> roots = _tree,
  void Function(_Node)? onActivate,
  Object? initialCursor,
  ValueChanged<_Node>? onCursorChanged,
  KeyEventResult Function(KeyEvent event, TreeRow<_Node>? row)? onKey,
  String Function(_Node node)? findText,
  Map<ShortcutActivator, Intent>? shortcuts,
}) async {
  final screen = await pumpComponent(
    tester,
    SizedBox(
      width: 900,
      height: 400,
      child: TreeTable<_Node>(
        semanticsId: 'tree',
        roots: roots,
        childrenOf: (n) => n.children,
        keyOf: (n) => n.name,
        onActivate: onActivate,
        initialCursor: initialCursor,
        onCursorChanged: onCursorChanged,
        onKey: onKey,
        findText: findText,
        columns: [
          GridColumn(label: 'Документ', value: (n) => n.name, id: 'name'),
          GridColumn(
            role: ColumnRole.amount,
            label: 'Дітей',
            value: (n) => '${n.children.length}',
            id: 'count',
          ),
        ],
      ),
    ),
    shortcuts: shortcuts,
  );
  return screen.first(TreeTableHarness.kind);
}

void main() {
  testWidgets('every node is open at first, a row a node with its level; '
      'the cells of the other columns are a table', (tester) async {
    final tree = await _pump(tester);
    expect(tree.rows, [
      'Рахунок',
      'Реалізація',
      'Податкова накладна',
      'Оплата',
      'Повернення',
    ]);
    expect(tree.depths, [0, 1, 2, 1, 0]);
    expect(tree.cell('Рахунок', 'Дітей'), '2');
    expect(tree.cursor, 0);
    expect(tree.semanticsIds, contains('grid:tree/2'));
  });

  testWidgets('the keys of a tree without a mouse: ↓ ↑ End Home, ← closes '
      'and goes to the parent, → opens and goes to the first child', (
    tester,
  ) async {
    final tree = await _pump(tester);
    await tree.focus();
    expect(tree.hasFocus, isTrue);

    await tree.press(LogicalKeyboardKey.arrowDown);
    expect(tree.current, 'Реалізація');
    await tree.press(LogicalKeyboardKey.end);
    expect(tree.current, 'Повернення');
    await tree.press(LogicalKeyboardKey.home);
    expect(tree.current, 'Рахунок');

    // ← on an open node closes it, and the cursor stays on it.
    await tree.press(LogicalKeyboardKey.arrowLeft);
    expect(tree.rows, ['Рахунок', 'Повернення']);
    expect(tree.current, 'Рахунок');
    // → opens a closed node; on an open node it moves to the first child.
    await tree.press(LogicalKeyboardKey.arrowRight);
    expect(tree.isOpen('Рахунок'), isTrue);
    expect(tree.current, 'Рахунок');
    await tree.press(LogicalKeyboardKey.arrowRight);
    expect(tree.current, 'Реалізація');
    await tree.press(LogicalKeyboardKey.arrowRight);
    expect(tree.current, 'Податкова накладна');
    // ← on a leaf moves to its parent.
    await tree.press(LogicalKeyboardKey.arrowLeft);
    expect(tree.current, 'Реалізація');
    // The cursor follows its node when a node above it closes and opens.
    await tree.press(LogicalKeyboardKey.end);
    expect(tree.current, 'Повернення');
    await tree.select('Рахунок');
    await tree.press(LogicalKeyboardKey.space);
    expect(tree.rows, ['Рахунок', 'Повернення']);
    await tree.press(LogicalKeyboardKey.space);
    expect(tree.rows, hasLength(5));
    expect(tree.current, 'Рахунок');
  });

  testWidgets('- closes everything under the cursor, * opens it; a click '
      'on the arrow opens and closes', (tester) async {
    final tree = await _pump(tester);
    await tree.focus();
    await tree.collapseUnderCursor();
    expect(tree.rows, ['Рахунок', 'Повернення']);
    // → opens one level, so «Реалізація» stays closed.
    await tree.press(LogicalKeyboardKey.arrowRight);
    expect(tree.rows, ['Рахунок', 'Реалізація', 'Оплата', 'Повернення']);
    await tree.expandUnderCursor();
    expect(tree.rows, hasLength(5));

    await tree.toggle('Реалізація');
    expect(tree.shows('Податкова накладна'), isFalse);
    expect(tree.current, 'Реалізація');
    await tree.toggle('Реалізація');
    expect(tree.shows('Податкова накладна'), isTrue);
  });

  testWidgets('Enter and a double click go to the host; the cursor starts '
      'on the node asked and tells the host where it goes', (tester) async {
    final opened = <String>[];
    final cursor = <String>[];
    final tree = await _pump(
      tester,
      initialCursor: 'Оплата',
      onActivate: (n) => opened.add(n.name),
      onCursorChanged: (n) => cursor.add(n.name),
    );
    expect(tree.current, 'Оплата');
    await tree.focus();
    await tree.press(LogicalKeyboardKey.enter);
    expect(opened, ['Оплата']);
    await tree.press(LogicalKeyboardKey.arrowUp);
    expect(cursor.last, 'Податкова накладна');
    await tree.open('Реалізація');
    expect(opened, ['Оплата', 'Реалізація']);
    // With a host that opens the node, Enter does not close it.
    expect(tree.isOpen('Реалізація'), isTrue);
  });

  testWidgets('without a host Enter opens and closes, as Space', (
    tester,
  ) async {
    final tree = await _pump(tester);
    await tree.focus();
    await tree.press(LogicalKeyboardKey.enter);
    expect(tree.rows, ['Рахунок', 'Повернення']);
  });

  testWidgets('the keys of a browser (Space scrolls a page there) reach '
      'the tree', (tester) async {
    final tree = await _pump(tester, shortcuts: webShortcuts);
    await tree.focus();
    await tree.press(LogicalKeyboardKey.space);
    expect(tree.rows, ['Рахунок', 'Повернення']);
    await tree.press(LogicalKeyboardKey.arrowDown);
    expect(tree.current, 'Повернення');
  });

  testWidgets('nodes that come anew keep what the person closed and the '
      'cursor on its node', (tester) async {
    final tree = await _pump(tester);
    await tree.toggle('Реалізація');
    await tree.select('Оплата');
    // The same tree is built again (a data reload).
    await _pump(
      tester,
      roots: [
        const _Node('Рахунок', [
          _Node('Реалізація', [_Node('Податкова накладна')]),
          _Node('Оплата'),
          _Node('Оплата 2'),
        ]),
      ],
    );
    expect(tree.rows, ['Рахунок', 'Реалізація', 'Оплата', 'Оплата 2']);
    expect(tree.current, 'Оплата');
  });

  testWidgets('the keys of the host come first with the row under the '
      'cursor; the keys of the tree still work; Ctrl and Alt are the '
      "page's", (tester) async {
    final host = <String>[];
    final tree = await _pump(
      tester,
      onKey: (event, row) {
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.insert) {
          return KeyEventResult.ignored;
        }
        host.add(row!.node.name);
        return KeyEventResult.handled;
      },
    );
    await tree.focus();
    await tree.press(LogicalKeyboardKey.arrowDown);
    await tree.press(LogicalKeyboardKey.insert);
    expect(host, ['Реалізація']);
    await tree.press(LogicalKeyboardKey.arrowLeft);
    expect(tree.isOpen('Реалізація'), isFalse);
    await tree.keys.ctrl(LogicalKeyboardKey.insert);
    expect(host, ['Реалізація']);
  });

  testWidgets('a letter or a digit puts the cursor on the next row that has '
      'it; the characters typed one after another make one query; nothing '
      'found — the cursor stays', (tester) async {
    final moved = <String>[];
    final tree = await _pump(
      tester,
      findText: (n) => n.name,
      onCursorChanged: (n) => moved.add(n.name),
    );
    await tree.focus();
    expect(tree.current, 'Рахунок');
    await tree.typeKeys('п');
    expect(tree.current, 'Податкова накладна');
    // «по» still matches it; «пов» goes to the next row that has it.
    await tree.typeKeys('ов');
    expect(tree.current, 'Повернення');
    expect(moved, ['Податкова накладна', 'Повернення']);
    await tree.typeKeys('9');
    expect(tree.current, 'Повернення');
    // The tree's own keys are not added to the search.
    await tree.press(LogicalKeyboardKey.home);
    await tree.collapseUnderCursor();
    expect(tree.rows, ['Рахунок', 'Повернення']);
  });

  testWidgets('without a text to find, a letter is not the tree\'s', (
    tester,
  ) async {
    final tree = await _pump(tester);
    await tree.focus();
    await tree.typeKeys('п');
    expect(tree.current, 'Рахунок');
  });

  testWidgets('reveal: the nodes above a closed node open, the cursor goes '
      'to it and the host hears of it', (tester) async {
    final moved = <String>[];
    final tree = await _pump(tester, onCursorChanged: (n) => moved.add(n.name));
    await tree.focus();
    await tree.press(LogicalKeyboardKey.arrowLeft);
    expect(tree.rows, ['Рахунок', 'Повернення']);
    await tree.reveal('Податкова накладна');
    expect(tree.current, 'Податкова накладна');
    expect(tree.isOpen('Рахунок'), isTrue);
    expect(tree.isOpen('Реалізація'), isTrue);
    expect(moved.last, 'Податкова накладна');
    // A key that matches no node does nothing.
    await tree.reveal('Немає');
    expect(tree.current, 'Податкова накладна');
  });

  testWidgets('the keys of the tree that move the cursor tell the host: → '
      'to the first child, ← to the parent («Назад» puts the cursor back '
      'where it was)', (tester) async {
    final moved = <String>[];
    final tree = await _pump(tester, onCursorChanged: (n) => moved.add(n.name));
    await tree.focus();
    await tree.press(LogicalKeyboardKey.arrowRight);
    expect(tree.current, 'Реалізація');
    expect(moved, ['Реалізація']);
    await tree.press(LogicalKeyboardKey.arrowRight);
    expect(moved.last, 'Податкова накладна');
    // ← to the parent, ← closes it, ← to its parent
    for (var i = 0; i < 3; i++) {
      await tree.press(LogicalKeyboardKey.arrowLeft);
    }
    expect(tree.current, 'Рахунок');
    expect(moved.last, 'Рахунок');
  });
}
