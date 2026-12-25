// Tests a reference cell of a tabular section: typing opens the list under the
// cell (the same list and the same code as under a header field,
// `RefSuggestController`), not the full picker:
// * ↑ ↓ move the cursor of the list, not the rows of the table;
// * Enter takes the match and goes on to the next cell, and so does Tab;
// * Esc closes the list and keeps the cell in edit with its old value; a second
//   Esc leaves the cell;
// * Ins in the list creates the item in the quick card, and outside the list it
//   adds a row; F4 opens the picker with the typed text;
// * the list follows the choice conditions of the cell and opens above the cell
//   near the bottom of the window;
// * the grid is `table:<name>` and every cell `table:<name>/<row>/field:…` in
//   the semantics tree.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart'
    show refKeepsTypedKeys;

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

const _newItemId = '0192f000-0000-7000-8000-0000000000f2';

/// The invoice with `catalog.new` / `catalog.save` / `catalog.get` for the
/// quick card of a new item.
FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('choice.links.calculate', {
    'changes': <Object?>[],
    'notices': <Object?>[],
  })
  ..on(
    'catalog.new',
    (p) => {
      'item': {
        'name': p['name'] ?? '',
        'parent': null,
        'isGroup': false,
        'data': <String, Object?>{},
      },
      'repr': <String, Object?>{},
    },
  )
  ..on('catalog.save', (p) {
    final item = asJsonMap(p['item']);
    return {
      ...item,
      'id': _newItemId,
      'type': p['type'],
      'deletionMark': false,
    };
  })
  ..on(
    'catalog.get',
    (p) => [...counterparties, ...items].firstWhere((i) => i['id'] == p['id']),
  );

/// Opens the invoice with the cursor on «Номенклатура» of row 1 of the goods.
Future<(TestApp, TableSectionGridHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
  final goods = app.documentForm.table('goods');
  expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
  await goods.select(0, 'Номенклатура');
  return (app, goods);
}

/// Types [text] into the current cell and lets the list for it come.
Future<void> _type(
  TestApp app,
  TableSectionGridHarness goods,
  String text,
) async {
  await goods.typeLikeBrowser(text);
  await app.screen.awaitRefSuggest();
}

JsonMap _sentRow(FakeRpc rpc, [int row = 0]) {
  final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
  return asJsonMap(asJsonList(asJsonMap(sent['tables'])['goods'])[row]);
}

void main() {
  testWidgets('typing opens the list under the cell, not the picker; Enter '
      'takes the match and goes on to the next cell', (tester) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await _type(app, goods, 'стіл');
    expect(app.screen.picker, isNotShown);
    expect(goods.isEditing, isTrue);
    expect(goods.editorText, 'стіл');
    final list = goods.suggest;
    expect(list.rows, ['Стілець офісний', 'Стіл письмовий']);
    expect(list.cursor, 0);

    await goods.keys.arrowDown();
    expect(list.cursor, 1);
    expect(goods.currentCell, (0, 0), reason: '↓ is the list’s, not a row');
    await goods.keys.arrowUp();
    await goods.keys.arrowDown();
    expect(list.cursor, 1);

    await goods.keys.enter();
    expect(goods.isSuggesting, isFalse);
    expect(goods.isEditing, isFalse);
    expect(goods.cell(0, 'Номенклатура').text, 'Стіл письмовий');
    // The node of the cell gives the value that the cell shows; otherwise it
    // would be empty in the page after a choice.
    expect(goods.semanticsTextOf('table:goods/0/field:item'), 'Стіл письмовий');
    expect(_sentRow(rpc)['item'], itemTableId);
    expect(goods.currentColumn, startsWith('Кількість'));
    expect(goods.hasFocus, isTrue);
  });

  testWidgets('Tab takes the match and goes on', (tester) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await _type(app, goods, 'письм');
    expect(goods.suggest.rows, ['Стіл письмовий']);
    await goods.keys.tab();
    expect(goods.isSuggesting, isFalse);
    expect(goods.isEditing, isFalse);
    expect(_sentRow(rpc)['item'], itemTableId);
    expect(goods.currentColumn, startsWith('Кількість'));
  });

  testWidgets('Esc closes the list, the cell keeps editing with the old '
      'value; a second Esc leaves the cell', (tester) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    final recalcs = rpc.count('doc.recalculate');
    await _type(app, goods, 'пис');
    expect(goods.suggest, isShown);

    await goods.keys.escape();
    expect(goods.isSuggesting, isFalse);
    expect(goods.isEditing, isTrue);
    expect(goods.editorText, 'Стілець офісний');
    expect(app.location, '/documents/$invoiceId', reason: 'Esc was the list’s');

    // Typing again searches again.
    await _type(app, goods, 'ш');
    expect(goods.editorText, 'ш');
    expect(goods.suggest, isShown);
    await goods.keys.escape();

    await goods.keys.escape();
    expect(goods.isEditing, isFalse);
    expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
    expect(rpc.count('doc.recalculate'), recalcs);
    expect(goods.currentCell, (0, 0));
    expect(app.location, '/documents/$invoiceId');
  });

  testWidgets('F4 in the list opens the picker with the typed text', (
    tester,
  ) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await _type(app, goods, 'пис');
    await goods.openPicker();
    expect(goods.isSuggesting, isFalse);
    final picker = app.screen.picker;
    expect(picker.title, 'Вибір: Номенклатура');
    expect(picker.searchText, 'пис');
    await picker.chooseSelected();
    expect(_sentRow(rpc)['item'], itemTableId);
    expect(goods.currentColumn, startsWith('Кількість'));
  });

  testWidgets('Ins in the list creates the item in the quick card: the cell '
      'gets it and the cursor goes on; outside the list Ins adds a row', (
    tester,
  ) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await _type(app, goods, 'Шафа');
    final list = goods.suggest;
    expect(list.status, 'Нічого не знайдено');
    expect(list.cursorOnCreate, isTrue);

    await goods.insertRow();
    expect(goods.rowCount, 1, reason: 'Ins of the list adds no row');
    final card = app.screen.card;
    expect(card, isShown);
    expect(rpc.lastParams('catalog.new')['name'], 'Шафа');
    final choice = asJsonMap(rpc.lastParams('catalog.new')['choice']);
    expect((choice['table'], choice['field']), ('goods', 'item'));

    await card.form.saveAndClose();
    expect(card, isNotShown);
    expect(goods.cell(0, 'Номенклатура').text, 'Шафа');
    expect(_sentRow(rpc)['item'], _newItemId);
    expect(goods.currentColumn, startsWith('Кількість'));
    expect(goods.hasFocus, isTrue);

    await goods.insertRow();
    expect(goods.rowCount, 2);
  });

  testWidgets('the list asks with the choice conditions of the cell', (
    tester,
  ) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await _type(app, goods, 'с');
    final choice = asJsonMap(rpc.lastParams('catalog.list')['choice']);
    expect((choice['table'], choice['field']), ('goods', 'item'));
    expect(asJsonMap(choice['row'])['item'], itemChairId);
  });

  testWidgets('near the bottom of the window the list opens above the cell', (
    tester,
  ) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await _type(app, goods, 'с');
    expect(
      goods.suggest.rect.top,
      greaterThan(goods.cell(0, 'Номенклатура').rect.center.dy),
      reason: 'room below the first row',
    );
    await goods.keys.escape();
    await goods.keys.escape();

    // The smallest window the program is checked at, the postings collapsed;
    // rows down to its bottom: Ins puts the cursor on «Номенклатура» of the new
    // row.
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    await app.documentForm.panels.toggle();
    await goods.select(0, 'Номенклатура');
    for (var i = 0; i < 30; i++) {
      await goods.insertRow();
    }
    expect(goods.currentCell, (30, 0));
    await _type(app, goods, 'с');
    final cell = goods.editor.rect;
    final list = goods.suggest.rect;
    expect(list.bottom, lessThan(cell.center.dy));
    expect(list.top, greaterThanOrEqualTo(0));
    expect(list.height, greaterThan(cell.height * 3));
  }, skip: tableLayoutOnly);

  testWidgets('Enter on an empty reference cell opens the list; Alt+↓ too', (
    tester,
  ) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await goods.insertRow();
    expect(goods.currentCell, (1, 0));
    await goods.keys.enter();
    await app.screen.awaitRefSuggest();
    expect(goods.suggest.rows, contains('Стіл письмовий'));
    expect(app.screen.picker, isNotShown);
    // With nothing typed, nothing is under the cursor: Enter leaves the cell
    // empty and moves on (Enter never picks the first item).
    expect(goods.suggest.cursor, -1);
    await goods.keys.enter();
    expect(goods.isSuggesting, isFalse);
    expect(goods.rowData[1]['item'], isNull);
    expect(goods.currentCell.$1, 1);
    expect(goods.currentCell.$2, greaterThan(0));

    // ↓ puts the cursor on the first match; Enter takes it.
    await goods.select(1, 'Номенклатура');
    await goods.keys.enter();
    await app.screen.awaitRefSuggest();
    await goods.keys.arrowDown();
    expect(goods.suggest.cursor, 0);
    await goods.keys.enter();
    expect(goods.rowData[1]['item'], isNotNull);

    await goods.select(0, 'Номенклатура');
    await goods.keys.alt(LogicalKeyboardKey.arrowDown);
    await app.screen.awaitRefSuggest();
    expect(goods.isSuggesting, isTrue);
    expect(goods.editorText, '');
  });

  testWidgets('a filled reference cell opens the same list as an empty one '
      '— Enter, F2, a double click — its value under the cursor; Enter goes '
      'on without a change; F4 opens the picker (mobile backlog, «поле-'
      'посилання в гріді»)', (tester) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    final opens = <String, Future<void> Function()>{
      'Enter': goods.keys.enter,
      'F2': goods.keys.edit,
      'a double click': () => goods.cell(0, 'Номенклатура').doubleTap(),
    };
    for (final MapEntry(key: how, value: open) in opens.entries) {
      // Back to «Номенклатура» by the keys: a second click on the cell would be
      // a double click.
      if (goods.currentCell != (0, 0)) await goods.keys.arrowLeft();
      expect(goods.currentCell, (0, 0), reason: how);
      await open();
      await app.screen.awaitRefSuggest();
      expect(app.screen.picker, isNotShown, reason: how);
      expect(goods.isSuggesting, isTrue, reason: how);
      final list = goods.suggest;
      expect(list.rows, contains('Стілець офісний'));
      expect(list.cursor, list.rows.indexOf('Стілець офісний'));
      final sent = rpc.count('doc.recalculate');
      await goods.keys.enter();
      expect(goods.isSuggesting, isFalse);
      expect(goods.isEditing, isFalse);
      expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
      expect(goods.currentColumn, startsWith('Кількість'));
      expect(rpc.count('doc.recalculate'), sent, reason: 'the value stays');
    }

    // ↓ from the value moves on to the next row of the list; Enter takes it.
    await goods.keys.arrowLeft();
    await goods.keys.enter();
    await app.screen.awaitRefSuggest();
    await goods.keys.arrowDown();
    expect(goods.suggest.cursor, 1);
    await goods.keys.enter();
    expect(goods.cell(0, 'Номенклатура').text, 'Стіл письмовий');

    // F4: the full picker on the value of the cell.
    await goods.keys.arrowLeft();
    await goods.openPicker();
    expect(app.screen.picker.title, 'Вибір: Номенклатура');
    expect(goods.isSuggesting, isFalse);
  });

  testWidgets('Shift+F4 clears a reference cell, as it clears a header '
      'field — also while its list is open', (tester) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await goods.keys.shift(LogicalKeyboardKey.f4);
    expect(app.screen.picker, isNotShown);
    expect(goods.rowData[0]['item'], isNull);
    expect(_sentRow(rpc)['item'], isNull);
    expect(goods.currentCell, (0, 0));
    expect(goods.hasFocus, isTrue);

    await goods.keys.arrowDown(); // nothing below: the cursor stays
    await goods.insertRow();
    await _type(app, goods, 'стіл');
    await goods.keys.shift(LogicalKeyboardKey.f4);
    expect(goods.isSuggesting, isFalse);
    expect(goods.isEditing, isFalse);
    expect(goods.rowData[1]['item'], isNull);
  });

  // Del deletes the row when the cell is not being edited, a reference cell
  // like any other, filled or empty; while the cell is being edited, Del
  // deletes a character of the typed text.
  testWidgets('Del on a reference cell deletes the row, filled or emptied '
      'by Shift+F4; while typing in it Del deletes a character', (
    tester,
  ) async {
    final rpc = _rpc();
    final (app, goods) = await _open(tester, rpc);
    await goods.insertRow();
    await goods.insertRow();
    expect(goods.rowCount, 3);

    // While typing, Del belongs to the text, and the row stays.
    await goods.select(0, 'Номенклатура');
    await _type(app, goods, 'стіл');
    await goods.keys.send(LogicalKeyboardKey.arrowLeft);
    await tester.pump();
    await goods.keys.send(LogicalKeyboardKey.delete);
    await tester.pump();
    expect(goods.isEditing, isTrue);
    expect(goods.editorText, 'сті');
    expect(goods.rowCount, 3);
    await goods.keys.escape();
    await goods.keys.escape();
    expect(goods.isEditing, isFalse);

    // On a filled cell that is not being edited, Del removes the row, not the
    // value of the cell.
    expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
    await goods.deleteRow();
    expect(goods.rowCount, 2);

    // A cell emptied by Shift+F4: Del deletes its row too.
    await goods.select(0, 'Номенклатура');
    await goods.keys.clear();
    expect(goods.rowData[0]['item'], isNull);
    await goods.deleteRow();
    expect(goods.rowCount, 1);
  });

  testWidgets('the grid and its cells have unique semantic ids', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final (_, goods) = await _open(tester, _rpc());
    await goods.insertRow();
    expect(goods.hasUniqueSemanticIds, isTrue);
    semantics.dispose();
  }, skip: tableLayoutOnly);

  group('the web: a key whose text never came', () {
    setUp(() => refKeepsTypedKeys = true);
    tearDown(() => refKeepsTypedKeys = false);

    testWidgets('the second letter, typed while the browser moved its input '
        'into the cell editor, is kept: «Сав» stays «Сав», not «Св»', (
      tester,
    ) async {
      final rpc = _rpc();
      final (app, goods) = await _open(tester, rpc);
      // «С» opens the editor (the grid types it); «а» reaches the editor only
      // as a key, because the browser loses its text; «в» arrives as usual.
      await goods.typeLikeBrowser('с');
      await goods.typeLikeBrowser('т', withCharacter: true);
      expect(goods.editorText, 'ст');
      await goods.keys.down(keyOfCharacter('і'), character: 'і');
      await goods.keys.up(keyOfCharacter('і'));
      await goods.settle();
      expect(goods.editorText, 'сті', reason: 'the key without its text');
      await goods.typeLikeBrowser('л');
      await app.screen.awaitRefSuggest();
      expect(goods.editorText, 'стіл');
      expect(goods.suggest.rows, ['Стілець офісний', 'Стіл письмовий']);
    });

    // With the semantics tree on, «62.01» typed into a cell can become «6.01»
    // (1 time of 10): the key «2» arrives while the node of the cell still has
    // the DOM focus, so it brings no text, and the next keys arrive with their
    // text before the page runs the task that would type «2».
    testWidgets('a key with no text field focused in the page is typed at '
        'once, not after the next keys: «Сті» stays «Сті», not «Сі»', (
      tester,
    ) async {
      final rpc = _rpc();
      final (app, goods) = await _open(tester, rpc);
      await goods.typeLikeBrowser('с');
      expect(goods.editorText, 'с');
      await typeBeforeTheNextTask(goods, 'ті', keyOnly: {0});
      expect(goods.editorText, 'сті');
      await goods.typeLikeBrowser('л');
      await app.screen.awaitRefSuggest();
      expect(goods.editorText, 'стіл');
    });
  });
}
