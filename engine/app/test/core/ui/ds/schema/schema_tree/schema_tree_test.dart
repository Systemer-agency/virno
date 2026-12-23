// Tests `SchemaTree` («Дерево схеми»), a JSON Schema with the project's
// extensions shown as a tree of fields: what it shows, its keys, the long
// texts, the narrow layout and the identifiers.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/api_docs.dart';
import 'package:oblik/core/models/api_schema.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../features/api_docs/api_docs_fixtures.dart';
import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

/// A document with every kind of field the tree marks.
const _schema = <String, Object?>{
  'type': 'object',
  'required': ['type', 'org'],
  'properties': {
    'type': {'const': 'trade.sales_invoice'},
    'org': {r'$ref': '#/components/schemas/Id'},
    'header': {
      'type': 'object',
      'title': 'Шапка',
      'properties': {
        'counterparty': {
          'title': 'Покупець',
          'x-required': 'POST',
          'x-ref': {'kind': 'CATALOG', 'type': 'counterparty'},
          'anyOf': [
            {r'$ref': '#/components/schemas/Id'},
            {'type': 'null'},
          ],
        },
        'vatMode': {
          'title': 'Ціни',
          'type': ['string', 'null'],
          'enum': ['INCLUDED', 'EXCLUDED', null],
          'x-enumLabels': {
            'INCLUDED': 'Ціни включають ПДВ',
            'EXCLUDED': 'ПДВ зверху ціни',
          },
          'description':
              'Без договору — «Ціни включають ПДВ»; після вибору договору — '
              'як у договорі. Довгий опис має переноситися на кілька рядків, '
              'а не обрізатися на межі колонки, хоч би яким вузьким було '
              'вікно програми.',
        },
        'total': {
          'title': 'Всього',
          r'$ref': '#/components/schemas/Amount',
          'readOnly': true,
          'x-computed': true,
        },
        'meta': {r'$ref': '#/components/schemas/FieldMeta'},
      },
    },
    'tables': {
      'type': 'object',
      'properties': {
        'goods': {
          'type': 'array',
          'title': 'Товари',
          'items': {
            'type': 'object',
            'properties': {
              'qty': {
                'title': 'Кількість',
                r'$ref': '#/components/schemas/Amount',
              },
            },
          },
        },
      },
    },
  },
};

const _shared = <String, Object?>{
  'Id': {
    'type': 'string',
    'format': 'uuid',
    'title': 'Ідентифікатор',
    'description': 'UUID рядком',
  },
  'Amount': {
    'type': 'string',
    'title': 'Сума',
    'description': 'рядок із крапкою, 2 знаки',
    'x-scale': 2,
  },
};

List<SchemaNode> _nodes() => SchemaBuilder(schemas: _shared).fields(_schema);

Future<SchemaTreeHarness> _pump(
  WidgetTester tester, {
  List<SchemaNode>? nodes,
  Size window = const Size(1280, 700),
  double? width,
  ValueChanged<String>? onOpenLink,
  ValueChanged<String>? onCopied,
}) async {
  final screen = await pumpComponent(
    tester,
    SizedBox(
      width: width ?? window.width,
      height: window.height,
      child: SchemaTree(
        id: 'sample',
        nodes: nodes ?? _nodes(),
        autofocus: true,
        onOpenLink: onOpenLink,
        onCopied: onCopied,
      ),
    ),
    window: window,
  );
  return screen.first(SchemaTreeHarness.kind);
}

/// What the tree copies to the clipboard during the test.
List<String> _clipboard(WidgetTester tester) {
  final copied = <String>[];
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    },
  );
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    ),
  );
  return copied;
}

void main() {
  testWidgets('the roots are open; a field shows its type, name, marks, '
      'rules and values', (tester) async {
    final tree = await _pump(tester, onOpenLink: (_) {});
    // The roots and their fields are shown; the columns of a table stay
    // collapsed.
    expect(tree.paths, [
      'type',
      'org',
      'header',
      'header.counterparty',
      'header.vatMode',
      'header.total',
      'header.meta',
      'tables',
      'tables.goods',
    ]);
    expect(tree.depths, [0, 0, 0, 1, 1, 1, 1, 0, 1]);
    expect(tree.isOpen('header'), isTrue);
    expect(tree.isOpen('tables.goods'), isFalse);
    expect(tree.hasFocus, isTrue);
    expect(tree.currentPath, 'type');

    expect(tree.marksOf('org'), ['обов\'язкове']);
    expect(tree.row('org'), showsText('Id'));
    expect(tree.marksOf('header.counterparty'), [
      'обов\'язкове для проведення',
    ]);
    final counterparty = tree.row('header.counterparty');
    expect(counterparty, showsText('Id | null'));
    expect(counterparty, showsText('Покупець'));
    expect(
      counterparty,
      showsTextContaining('посилання на довідник «counterparty»'),
    );
    expect(
      counterparty,
      showsText('Відкрити: довідник «counterparty» (Enter)'),
    );
    // An enumeration: the values with their names, without «null».
    final vatMode = tree.row('header.vatMode');
    expect(vatMode, showsTextContaining('INCLUDED — Ціни включають ПДВ'));
    expect(vatMode, showsTextContaining('EXCLUDED — ПДВ зверху ціни'));
    expect(vatMode, hidesTextContaining('null —'));
    expect(tree.marksOf('header.total'), ['рахує сервер']);
    // A shared schema that the response does not include is shown as a link.
    expect(
      tree.row('header.meta'),
      showsText('Відкрити: схема «FieldMeta» (Enter)'),
    );
  });

  testWidgets('keys: arrows move and open, Enter and Space toggle, `*` opens '
      'everything, Home and End jump', (tester) async {
    final tree = await _pump(tester);
    await tree.keys.arrowDown();
    await tree.keys.arrowDown();
    expect(tree.currentPath, 'header');
    // ← closes an open field, → opens it again and then goes inside.
    await tree.keys.arrowLeft();
    expect(tree.isOpen('header'), isFalse);
    expect(tree.paths, ['type', 'org', 'header', 'tables', 'tables.goods']);
    await tree.keys.arrowRight();
    expect(tree.isOpen('header'), isTrue);
    await tree.keys.arrowRight();
    expect(tree.currentPath, 'header.counterparty');
    // ← on a leaf goes to its parent.
    await tree.keys.arrowLeft();
    expect(tree.currentPath, 'header');

    await tree.keys.end();
    expect(tree.currentPath, 'tables.goods');
    await tree.keys.enter();
    expect(tree.isOpen('tables.goods'), isTrue);
    expect(tree.paths.last, 'tables.goods[].qty');
    await tree.keys.space();
    expect(tree.isOpen('tables.goods'), isFalse);

    await tree.keys.home();
    expect(tree.cursor, 0);
    await tree.keys.pageDown();
    expect(tree.cursor, tree.rowCount - 1);
    await tree.keys.pageUp();
    expect(tree.cursor, 0);

    // `*` on «tables» opens the table and its columns.
    await tree.select('tables');
    await tree.keys.arrowLeft();
    expect(tree.isOpen('tables'), isFalse);
    await tree.expandUnderCursor();
    expect(tree.paths, containsAll(['tables.goods', 'tables.goods[].qty']));
  });

  testWidgets('the same fields built anew keep the cursor and what is '
      'open; another schema starts from the top', (tester) async {
    final nodes = ValueNotifier(_nodes());
    addTearDown(nodes.dispose);
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 1280,
        height: 700,
        child: ValueListenableBuilder(
          valueListenable: nodes,
          builder: (_, n, _) => SchemaTree(id: 'sample', nodes: n),
        ),
      ),
      window: const Size(1280, 700),
    );
    final tree = screen.first(SchemaTreeHarness.kind);
    await tree.focus();
    await tree.keys.end();
    await tree.keys.enter();
    expect(tree.isOpen('tables.goods'), isTrue);

    nodes.value = _nodes();
    await tree.settle();
    expect(tree.currentPath, 'tables.goods');
    expect(tree.isOpen('tables.goods'), isTrue);

    nodes.value = SchemaBuilder(schemas: _shared).fields(const {
      'type': 'object',
      'properties': {
        'a': {'type': 'string'},
      },
    });
    await tree.settle();
    expect(tree.paths, ['a']);
    expect(tree.currentPath, 'a');
  });

  testWidgets('Enter on a field with a link opens it; Ctrl+C copies the '
      'path', (tester) async {
    final copied = _clipboard(tester);
    final opened = <String>[];
    final told = <String>[];
    final tree = await _pump(
      tester,
      onOpenLink: opened.add,
      onCopied: told.add,
    );
    await tree.select('header.counterparty');
    await tree.keys.enter();
    expect(opened, ['catalog:counterparty']);
    await tree.copyPath();
    expect(copied, ['header.counterparty']);
    expect(told, ['header.counterparty']);

    await tree.openLink('header.meta');
    expect(opened.last, 'schema:FieldMeta');
    // A field with its own fields toggles on Enter even if it has a link.
    await tree.select('header');
    await tree.keys.enter();
    expect(tree.isOpen('header'), isFalse);
    expect(opened, hasLength(2));
  });

  testWidgets('the mouse: a click moves the cursor and takes the keyboard, '
      'the arrow toggles', (tester) async {
    final tree = await _pump(tester);
    await tree.select('header.vatMode');
    expect(tree.currentPath, 'header.vatMode');
    expect(tree.hasFocus, isTrue);
    await tree.toggle('tables.goods');
    expect(tree.isOpen('tables.goods'), isTrue);
    expect(tree.currentPath, 'tables.goods');
  });

  testWidgets('the line under the tree names the path and the type under '
      'the cursor', (tester) async {
    final tree = await _pump(tester);
    await tree.select('org');
    expect(tree, showsText('org  ·  Id — Ідентифікатор: UUID рядком'));
    await tree.select('header.total');
    expect(
      tree,
      showsText('header.total  ·  Amount — Сума: рядок із крапкою, 2 знаки'),
    );
  });

  testWidgets('a long description wraps: the row grows, nothing is cut', (
    tester,
  ) async {
    final tree = await _pump(tester, width: 760);
    final short = tree.row('org').size.height;
    final long = tree.row('header.vatMode').size.height;
    expect(long, greaterThan(short * 2));
    // The tree keeps its width: the text wraps instead of overflowing.
    expect(tree.row('header.vatMode').size.width, 760);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a narrow tree stacks the description under the name', (
    tester,
  ) async {
    final wide = await _pump(tester, width: 900);
    expect(wide.isStacked, isFalse);
    final narrow = await _pump(tester, width: 480);
    expect(narrow.isStacked, isTrue);
    expect(narrow.row('header.counterparty'), showsText('Покупець'));
    expect(tester.takeException(), isNull);
  });

  for (final size in const [
    Size(1280, 700),
    Size(1440, 900),
    Size(1920, 1080),
    Size(2560, 1440),
  ]) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()} and '
        'scrolls the cursor into view', (tester) async {
      final doc = ApiSchemaDoc.fromJson(
        apiFixture('api.schema.doc.sales_invoice'),
      );
      final nodes = SchemaBuilder.ofComponents(doc.components)
          .fields(doc.schema);
      final tree = await _pump(tester, nodes: nodes, window: size);
      expect(tree.size, size);
      await tree.focus();
      await tree.expandAll();
      // The last field is below the window: End shows it.
      await tree.keys.end();
      final last = tree.rowAt(tree.rowCount - 1);
      expect(last.isVisible, isTrue);
      expect(last.rect.bottom, lessThanOrEqualTo(size.height));
      await tree.keys.home();
      expect(tree.rowAt(0).isVisible, isTrue);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('identifiers: the tree is grid:<id>, a row grid:<id>/<n>', (
    tester,
  ) async {
    final tree = await _pump(tester);
    expect(
      tree.screen.semanticsIds,
      containsAll(['grid:sample', 'grid:sample/0', 'grid:sample/8']),
    );
  });

  testWidgets('an empty schema says so', (tester) async {
    final tree = await _pump(tester, nodes: const []);
    expect(tree, showsText('Полів немає'));
    expect(tree.rowCount, 0);
  });
}
