// Tests `JsonTree` («Дерево JSON»), any JSON shown as a tree: what it shows,
// its colours, its keys, the search over collapsed nodes, the lazy list for a
// large response and the identifiers.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _answer = <String, Object?>{
  'ref': 'doc:trade.sales_invoice',
  'title': 'Реалізація товарів і послуг',
  'schema': {
    'type': 'object',
    'required': ['type', 'org', 'date'],
    'properties': {
      'number': {
        'type': 'string',
        'title': 'Номер',
        'description': 'Порожній — сервер призначить номер з префіксом',
        'x-hint': 'РН-000001',
      },
      'date': {r'$ref': '#/components/schemas/Date'},
    },
  },
  'version': 3,
  'draft': false,
  'note': null,
  'tags': <Object?>[],
  'about': 'Комп’ютерне програмування',
};

Future<JsonTreeHarness> _pump(
  WidgetTester tester, {
  Object? value = _answer,
  Size window = const Size(1280, 700),
}) async {
  final screen = await pumpComponent(
    tester,
    SizedBox(
      width: window.width,
      height: window.height - 60,
      child: JsonTree(id: 'spec', value: value),
    ),
    window: window,
  );
  return screen.first(JsonTreeHarness.kind);
}

void main() {
  testWidgets('a node a line: the members of the answer and their nodes '
      'open, deeper ones closed; a container says how many nodes it has', (
    tester,
  ) async {
    final tree = await _pump(tester);
    expect(tree.paths, [
      'ref',
      'title',
      'schema',
      'schema.type',
      'schema.required',
      'schema.properties',
      'version',
      'draft',
      'note',
      'tags',
      'about',
    ]);
    expect(tree.depths.take(4), [0, 0, 0, 1]);
    expect(tree.rowText('title'), 'title: "Реалізація товарів і послуг"');
    expect(tree.rowText('schema'), 'schema: {…} 3 поля');
    expect(tree.rowText('schema.required'), 'required: […] 3 елементи');
    expect(tree.rowText('schema.properties'), 'properties: {…} 2 поля');
    expect(tree.rowText('version'), 'version: 3');
    expect(tree.rowText('draft'), 'draft: false');
    expect(tree.rowText('note'), 'note: null');
    expect(tree.rowText('tags'), 'tags: []');
    expect(tree.isOpen('schema'), isTrue);
    expect(tree.isOpen('schema.properties'), isFalse);
    // The line under the tree: the path and the value in full.
    expect(tree.cursor, 0);
    expect(tree.footer, contains('ref  ·  "doc:trade.sales_invoice"'));
  });

  testWidgets('the colours of machine text: names, strings, numbers and '
      'literals each their own; the font is monospace', (tester) async {
    final tree = await _pump(tester);
    final syntax = tree.syntax;
    Color? colorOf(String path, String piece) =>
        tree.rowPieces(path).firstWhere((p) => p.$1 == piece).$2?.color;
    expect(colorOf('title', 'title'), syntax.name);
    expect(colorOf('title', '"Реалізація товарів і послуг"'), syntax.string);
    expect(colorOf('version', '3'), syntax.literal);
    expect(colorOf('draft', 'false'), syntax.literal);
    expect(colorOf('schema', '{…} 3 поля'), syntax.punctuation);
    expect(tree.rowPieces('title').first.$2?.fontFamily, DsFont.mono);
  });

  testWidgets('keys: → opens and goes in, ← closes and goes up, Enter and '
      'Space open and close, * and - everything under the cursor', (
    tester,
  ) async {
    final tree = await _pump(tester);
    await tree.focus();
    await tree.select('schema.properties');
    expect(tree.hasFocus, isTrue);
    await tree.keys.press(LogicalKeyboardKey.arrowRight);
    expect(tree.isOpen('schema.properties'), isTrue);
    expect(tree.shows('schema.properties.number'), isTrue);
    await tree.keys.press(LogicalKeyboardKey.arrowRight);
    expect(tree.currentPath, 'schema.properties.number');
    await tree.keys.press(LogicalKeyboardKey.arrowRight);
    expect(tree.shows('schema.properties.number.title'), isTrue);
    await tree.keys.press(LogicalKeyboardKey.arrowDown);
    await tree.keys.press(LogicalKeyboardKey.arrowDown);
    expect(tree.currentPath, 'schema.properties.number.title');
    expect(tree.footer, contains('schema.properties.number.title  ·  "Номер"'));
    await tree.keys.press(LogicalKeyboardKey.arrowLeft);
    expect(tree.currentPath, 'schema.properties.number');
    await tree.keys.press(LogicalKeyboardKey.arrowLeft);
    expect(tree.isOpen('schema.properties.number'), isFalse);
    await tree.keys.enter();
    expect(tree.isOpen('schema.properties.number'), isTrue);
    await tree.keys.press(LogicalKeyboardKey.space);
    expect(tree.isOpen('schema.properties.number'), isFalse);

    await tree.select('schema');
    await tree.collapseUnderCursor();
    expect(tree.isOpen('schema'), isFalse);
    expect(tree.shows('schema.type'), isFalse);
    await tree.expandUnderCursor();
    // A name that a script can write after a dot stays that way; any other goes
    // in brackets.
    expect(tree.shows(r'schema.properties.date.$ref'), isTrue);
    expect(tree.shows('schema.properties.number["x-hint"]'), isTrue);
    expect(tree.shows('schema.required[2]'), isTrue);
    expect(tree.rowText('schema.required[2]'), '2: "date"');

    await tree.keys.end();
    expect(tree.currentPath, 'about');
    await tree.keys.home();
    expect(tree.currentPath, 'ref');
  });

  testWidgets('the buttons open and close everything', (tester) async {
    final tree = await _pump(tester);
    await tree.expandButton.tap();
    expect(tree.shows('schema.properties.number.description'), isTrue);
    await tree.collapseButton.tap();
    expect(tree.paths, [
      'ref',
      'title',
      'schema',
      'version',
      'draft',
      'note',
      'tags',
      'about',
    ]);
  });

  testWidgets('the search finds names and values in closed nodes, opens the '
      'way to them, marks the pieces; Enter and Shift+Enter go round the '
      'hits; ↓ goes into the tree; Esc clears', (tester) async {
    final tree = await _pump(tester);
    expect(tree.hitCount, '');
    await tree.searchFor('НОМЕР');
    // «number» has no «номер»; its title and description do
    expect(tree.matches, [
      '/schema/properties/number/title',
      '/schema/properties/number/description',
    ]);
    expect(tree.hitCount, '1 з 2');
    expect(tree.currentPath, 'schema.properties.number.title');
    expect(tree.isOpen('schema.properties'), isTrue);
    expect(tree.markedIn('schema.properties.number.title'), ['Номер']);
    expect(tree.markedIn('schema.properties.number.description'), ['номер']);
    expect(tree.searchHasFocus, isTrue);

    await tree.keys.enter();
    expect(tree.hitCount, '2 з 2');
    expect(tree.currentPath, 'schema.properties.number.description');
    await tree.keys.enter();
    expect(tree.hitCount, '1 з 2');
    await tree.previousMatch();
    expect(tree.hitCount, '2 з 2');
    await tree.keys.press(LogicalKeyboardKey.f3);
    expect(tree.hitCount, '1 з 2');
    await tree.nextButton.tap();
    expect(tree.hitCount, '2 з 2');

    await tree.search.focus();
    await tree.keys.press(LogicalKeyboardKey.arrowDown);
    expect(tree.hasFocus, isTrue);
    // F3 in the tree moves on through the hits.
    await tree.keys.press(LogicalKeyboardKey.f3);
    expect(tree.hitCount, '1 з 2');

    await tree.search.focus();
    await tree.keys.escape();
    expect(tree.search.text, '');
    expect(tree.hitCount, '');
    expect(tree.markedIn('schema.properties.number.title'), isEmpty);

    // Searches for a name, a word with any apostrophe, and something absent.
    await tree.searchFor('propert');
    expect(tree.currentPath, 'schema.properties');
    expect(tree.markedIn('schema.properties'), ['propert']);
    await tree.searchFor("комп'ютерне");
    expect(tree.currentPath, 'about');
    await tree.searchFor('немає такого');
    expect(tree.hitCount, 'Не знайдено');
    expect(tree.matches, isEmpty);
  });

  testWidgets('Ctrl+F in the tree puts the keyboard into the search', (
    tester,
  ) async {
    final tree = await _pump(tester);
    await tree.focus();
    await tree.keys.ctrl(LogicalKeyboardKey.keyF);
    expect(tree.searchHasFocus, isTrue);
  });

  testWidgets(
    'the letters typed at once after Ctrl+F are all in the search (web, «єсв» became «св»)',
    (tester) async {
      // The browser's text input is not the search's yet.
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      final tree = await _pump(tester);
      await tree.focus();
      await tree.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'номер');
      expect(tree.searchHasFocus, isTrue);
      expect(tree.search.text, 'номер');
    },
  );

  testWidgets('a big answer is lazy: only the rows on the screen are built; '
      'End and a hit at the end jump there at once', (tester) async {
    final big = <String, Object?>{
      'methods': [
        for (var i = 0; i < 5000; i++) {'name': 'm$i', 'summary': 'Метод $i'},
      ],
    };
    final tree = await _pump(tester, value: big);
    expect(tree.rowCount, 5001);
    expect(tree.builtPositions.length, lessThan(100));
    await tree.focus();
    await tree.keys.end();
    expect(tree.cursor, 5000);
    expect(tree.builtPositions, contains(5000));

    await tree.searchFor('Метод 4999');
    expect(tree.currentPath, 'methods[4999].summary');
    expect(tree.builtPositions, contains(tree.cursor));
    expect(tree.isOpen('methods[4999]'), isTrue);
  });

  testWidgets('the tree and its rows have identifiers; a scalar answer is '
      'one row', (tester) async {
    var tree = await _pump(tester);
    expect(tree.screen.hasId('grid:spec'), isTrue);
    expect(tree.screen.hasId('grid:spec/0'), isTrue);
    expect(tree.screen.hasId('field:spec.search'), isTrue);
    expect(tree.rowAt(1).text, 'title: "Реалізація товарів і послуг"');

    tree = await _pump(tester, value: 'Лише рядок');
    expect(tree.rowCount, 1);
    expect(tree.rowAt(0).text, '"Лише рядок"');
  });

  for (final size in [const Size(1280, 700), const Size(390, 844)]) {
    testWidgets('lays out at ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final tree = await _pump(tester, window: size);
      await tree.expandButton.tap();
      expect(tester.takeException(), isNull);
      expect(tree.rowCount, greaterThan(10));
      // The search box takes the room the buttons leave, up to its maximum
      // width (on a phone too it takes all of that room, not half); the hit
      // controls come right after it, with «Розгорнути все» and «Згорнути все»
      // at the right edge.
      final search = tree.search.rect;
      final previous = tree.previousButton.rect;
      expect(search.left, DsSpace.xl);
      expect(
        search.width,
        closeTo(
          (previous.left - DsSpace.md - DsSpace.xl).clamp(
            0,
            DsJsonTree.searchMaxWidth,
          ),
          0.5,
        ),
      );
      expect(previous.left, closeTo(search.right + DsSpace.md, 0.5));
      expect(
        tree.collapseButton.rect.right,
        closeTo(size.width - DsSpace.xl, 0.5),
      );
    });
  }
}
