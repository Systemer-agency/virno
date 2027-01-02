// Tests the rows of a tabular section as cards, a mode of the same grid.
// * «auto»: cards in a phone window, a table on a tablet and wider;
// * what a collapsed card shows comes from the metadata alone: a made-up type
//   of 22 columns, and a table part that a module turns into rows through the
//   slot `documentForm`;
// * the current row is expanded into a form of the very cells of the table: the
//   same editors, keys and commands of the row;
// * switching the layout keeps the cursor and the typed value, and the choice
//   is kept on the device;
// * the empty table says how to add a row with what is at hand (the scenarios
//   of the keys, the commands and the empty table run in a desktop window with
//   the cards chosen, because the table tabs of the form belong to the phone
//   form tests);
// * a document of 200 rows builds only the cards in view, both in its own box
//   and in the single scroll of a phone form.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/form_grid/form_body.dart';
import 'package:oblik/core/ui/page_frame/compact_window.dart';
import 'package:oblik/shell/routes.dart';

import '../../core/ui/form_grid/form_grid_harness.dart';
import '../../harness_core/harness.dart';
import '../../proof/proof_fixtures.dart';
import '../../support/fake_rpc.dart';
import '../../support/test_app.dart';

Future<(TestApp, DocumentFormHarness)> _open(
  WidgetTester tester, {
  FakeRpc? rpc,
  List<ClientModule>? modules,
  Size window = WindowSize.phone,
  Map<String, String> store = const {'session.period': '2026-03'},
  bool foldedMenu = false,
}) async {
  final app = await pumpApp(
    tester,
    rpc ?? proofRpc(),
    location: AppRoutes.document(actId),
    window: window,
    modules: modules,
    store: store,
    foldedMenu: foldedMenu,
  );
  // On a phone the table lies in the scroll of the form, under the fields.
  if (CompactWindow.isCompact(window)) {
    await app.documentForm
        .first(FormBodyHarness.kind)
        .scrollToBox(FormBody.restKey);
  }
  return (app, app.documentForm);
}

/// A made-up table of 22 columns, with the required reference sixth, two
/// numbers that a user types, money that the server computes, a date, enums, a
/// flag and texts: what a wide table part of a module looks like.
JsonMap _wideTable() => {
  'name': 'samples',
  'label': 'Зразки',
  'fields': [
    fieldOf('code', 'Код зразка', 'STRING'),
    fieldOf('lot', 'Партія', 'PERIOD'),
    fieldOf('bottledOn', 'Розлито', 'DATE'),
    fieldOf('color', 'Колір', 'ENUM', enumValues: colors),
    fieldOf('note', 'Примітка', 'TEXT'),
    fieldOf('variety', 'Сорт', 'REF', refType: varietyType, required: true),
    fieldOf('bottles', 'Пляшок', 'QTY'),
    fieldOf('price', 'Ціна', 'PRICE'),
    fieldOf('sum', 'Сума', 'AMOUNT', readOnly: true, computed: true),
    fieldOf('vat', 'ПДВ', 'AMOUNT', readOnly: true, computed: true),
    fieldOf('total', 'Усього', 'AMOUNT', readOnly: true, computed: true),
    fieldOf('blind', 'Наосліп', 'BOOL'),
    fieldOf('verdict', 'Оцінка', 'ENUM', enumValues: verdicts),
    for (var i = 1; i <= 9; i++) fieldOf('extra$i', 'Ознака $i', 'STRING'),
  ],
};

JsonMap _wideRow(String variety, String id, int bottles) => {
  'code': 'З-$bottles',
  'lot': '2025-09',
  'variety': id,
  r'variety$': variety,
  'bottles': '$bottles',
  'price': '150.0000',
  'sum': '${bottles * 150}.00',
  'vat': '${bottles * 30}.00',
  'total': '${bottles * 180}.00',
  'blind': true,
};

FakeRpc _wideRpc({int rows = 2}) {
  final act = tastingAct();
  return proofRpc(
    meta: tastingMeta(tables: [_wideTable(), marksTable(), costsTable()]),
    act: {
      ...act,
      'tables': {
        ...asJsonMap(act['tables']),
        'samples': [
          _wideRow('Мерло', merlotId, 3),
          _wideRow('Рислінг', rieslingId, 2),
          for (var i = 2; i < rows; i++)
            _wideRow('Сапераві', sapereviId, i + 1),
        ],
      },
    },
  );
}

void main() {
  testWidgets('auto: cards in a phone window, a table on a tablet and on '
      'the desktop', (tester) async {
    var (_, form) = await _open(tester);
    expect(form.table('marks').showsCards, isTrue);
    (_, form) = await _open(tester, window: WindowSize.tablet);
    expect(form.table('marks').showsCards, isFalse);
    (_, form) = await _open(tester, window: const Size(1280, 700));
    expect(form.table('marks').showsCards, isFalse);
  });

  testWidgets('a card of 22 columns is made of the metadata: the required '
      'reference titles it, the last amount stands on the right, the numbers '
      'a person types read «кількість × ціна»; the current row is a form of '
      'all its columns', (tester) async {
    final (_, form) = await _open(tester, rpc: _wideRpc());
    final samples = form.table('samples');
    expect(samples.showsCards, isTrue);
    final second = samples.card(1);
    expect(second.isExpanded, isFalse);
    expect(second.number, 2);
    expect(second.title, 'Рислінг');
    expect(second.amount, '360,00');
    expect(second.detail, '2,000 × 150,0000');

    // A document opens as a short list, with no card expanded yet.
    expect(samples.card(0).isExpanded, isFalse);
    expect(samples.card(0).title, 'Мерло');

    // In the current row, every column of the table is a field of its form.
    await samples.expandCard(0);
    expect(samples.expandedRow, 0);
    expect(samples.columns, hasLength(22));
    for (final column in samples.columns) {
      expect(samples.cell(0, column).exists, isTrue, reason: column);
    }
    expect(samples.cell(0, 'Сорт').text, 'Мерло');
    expect(samples.cell(0, 'Усього').text, '540,00');
    // The commands of the row are in its header.
    expect(samples.cardAction('row-card-copy'), isShown);
    expect(samples.cardAction('row-card-remove'), isShown);
  });
  testWidgets('the keys in the cards: Enter goes from field to field and '
      'on to the next card, ↑ ↓ to the card above and below, Ins adds an '
      'expanded row, F9 and Del act on the current one', (tester) async {
    final (_, form) = await _open(
      tester,
      window: const Size(1280, 700),
      store: const {
        'session.period': '2026-03',
        'ui.gridLayout.table.costs': 'cards',
        'ui.gridLayout.table.marks': 'cards',
      },
    );
    await form.showTable('costs');
    final costs = form.table('costs');
    await costs.select(0, 'Стаття');
    expect(costs.expandedRow, 0);
    await costs.typeCell('Келихи кришталеві');
    expect(costs.currentCell, (0, 1), reason: 'Enter: the next field');
    await costs.typeCell('450');
    expect(costs.currentCell, (1, 0), reason: 'from the last field on');
    expect(costs.expandedRow, 1);
    expect(costs.cell(0, 'Стаття').text, 'Келихи кришталеві');
    expect(costs.cell(0, 'Сума').text, '450,00');

    await costs.keys.arrowUp();
    expect(costs.currentCell.$1, 0);
    await costs.keys.arrowDown();
    expect(costs.currentCell.$1, 1);

    await costs.insertRow();
    expect(costs.rowCount, 3);
    expect(costs.currentCell, (2, 0));
    expect(costs.expandedRow, 2);
    expect(costs.isEditing, isFalse, reason: 'no screen keyboard by itself');

    await costs.deleteRow();
    expect(costs.rowCount, 2);
    await costs.copyRow();
    expect(costs.rowCount, 3);
    expect(costs.rowTexts(2), costs.rowTexts(1));
  });

  testWidgets('the commands in the header of the expanded card and «+ Рядок» '
      'under the cards', (tester) async {
    final (_, form) = await _open(
      tester,
      window: const Size(1280, 700),
      store: const {
        'session.period': '2026-03',
        'ui.gridLayout.table.costs': 'cards',
        'ui.gridLayout.table.marks': 'cards',
      },
    );
    await form.showTable('costs');
    final costs = form.table('costs');
    await costs.expandCard(1);
    expect(costs.cardAction('row-card-down').isEnabled, isFalse);
    await costs.cardAction('row-card-up').touch();
    expect(costs.rowData.first['item'], 'Сир');
    expect(costs.currentCell.$1, 0);
    await costs.cardAction('row-card-copy').touch();
    expect(costs.rowCount, 3);
    expect(costs.currentCell.$1, 1);
    await costs.cardAction('row-card-remove').touch();
    expect(costs.rowCount, 2);

    await costs.cardsAddButton.touch();
    expect(costs.rowCount, 3);
    expect(costs.currentCell, (2, 0));
    expect(costs.expandedRow, 2);
    expect(costs.isEditing, isFalse);
  });

  testWidgets('switching the layout keeps the cursor and the typed value; '
      'the choice is kept on the device under the table', (tester) async {
    final (app, form) = await _open(tester, window: const Size(1280, 700));
    await form.showTable('costs');
    final costs = form.table('costs');
    expect(costs.showsCards, isFalse);
    await costs.select(1, 'Сума');
    await costs.edit();
    await costs.editor.enterText('77');

    // The switch in the corner of the header: the cards.
    expect(costs.layoutToggle.tooltip, 'Показати картками');
    await costs.layoutToggle.cards();
    expect(costs.showsCards, isTrue);
    expect(costs.currentCell, (1, 1));
    expect(costs.expandedRow, 1);
    expect(costs.isEditing, isFalse, reason: 'the edit is written');
    expect(costs.cell(1, 'Сума').text, '77,00');
    expect(app.store.getString('ui.gridLayout.table.costs'), 'cards');

    await costs.layoutToggle.table();
    expect(costs.showsCards, isFalse);
    expect(costs.currentCell, (1, 1));
    expect(app.store.getString('ui.gridLayout.table.costs'), isNull);

    // A phone keeps its own choice, a table here.
    final (_, phone) = await _open(
      tester,
      store: const {
        'session.period': '2026-03',
        'ui.gridLayout.table.marks': 'table',
      },
    );
    expect(phone.table('marks').showsCards, isFalse);
  });

  testWidgets('the empty table says how to add a row: Ins for the keys, «+» '
      'for a finger, «+ Рядок» under the cards', (tester) async {
    final rpc = proofRpc(act: tastingAct(marks: const []));
    var (_, form) = await _open(
      tester,
      rpc: rpc,
      window: const Size(1280, 700),
    );
    await form.showTable('marks');
    var marks = form.table('marks');
    expect(marks, showsText('Рядків немає. Натисніть Ins, щоб додати рядок.'));
    await marks.touch();
    expect(marks, showsText('Рядків немає. Додайте рядок кнопкою «+».'));

    (_, form) = await _open(
      tester,
      rpc: rpc,
      window: const Size(1280, 700),
      store: const {
        'session.period': '2026-03',
        'ui.gridLayout.table.costs': 'cards',
        'ui.gridLayout.table.marks': 'cards',
      },
    );
    await form.showTable('marks');
    marks = form.table('marks');
    expect(marks, showsText('Рядків немає. Додайте рядок кнопкою «+ Рядок».'));
    await marks.cardsAddButton.touch();
    expect(marks.rowCount, 1);
    expect(marks.expandedRow, 0);
  });

  testWidgets('a document of 200 rows in cards on a phone: the cards lie in '
      'the scroll of the form and only those near the part in view are '
      'built (mobile backlog «Швидкодія карток»); the card far down '
      'expands, the keys go on from it; in a box of its own only the cards '
      'in view are built', (tester) async {
    final watch = Stopwatch()..start();
    final (_, form) = await _open(tester, rpc: _wideRpc(rows: 200));
    final opened = watch.elapsedMilliseconds;
    final samples = form.table('samples');
    expect(samples.rowCount, 200);
    expect(samples.showsCards, isTrue);
    int built() => [
      for (var r = 0; r < 200; r++)
        if (samples.row(r).exists) r,
    ].length;
    // In a phone form every card is in the single scroll of the form and is
    // built only near the part in view; the others are boxes of their height.
    final first = built();
    expect(first, lessThan(60));
    expect(samples.builtRows.first, 0);

    watch.reset();
    await samples.expandCard(199);
    final reached = watch.elapsedMilliseconds;
    expect(samples.expandedRow, 199);
    expect(samples.cell(199, 'Сорт').text, 'Сапераві');

    watch.reset();
    for (var i = 0; i < 20; i++) {
      await samples.keys.arrowUp();
    }
    final up = watch.elapsedMilliseconds;
    expect(samples.expandedRow, 179);
    expect(samples.cell(179, 'Сорт').exists, isTrue);
    expect(built(), lessThan(80), reason: 'the cards around 179 only');
    expect(samples.builtRows, isNot(contains(0)));

    // A desktop window with the cards chosen: the box of the table part scrolls
    // its cards itself, lazily.
    watch.reset();
    final (_, desk) = await _open(
      tester,
      rpc: _wideRpc(rows: 200),
      window: const Size(1280, 700),
      store: const {
        'session.period': '2026-03',
        'ui.gridLayout.table.samples': 'cards',
      },
    );
    final deskOpened = watch.elapsedMilliseconds;
    final lazy = desk.table('samples');
    expect(lazy.showsCards, isTrue);
    final lazyBuilt = [
      for (var r = 0; r < 200; r++)
        if (lazy.row(r).exists) r,
    ].length;
    expect(lazyBuilt, lessThan(30));
    // ignore: avoid_print
    print(
      '200 rows in cards: phone form opened in $opened ms ($first cards '
      'built), the card 200 reached and expanded in $reached ms, 20 × ↑ in '
      '$up ms; desktop box opened in $deskOpened ms ($lazyBuilt built)',
    );
  });

  testWidgets('a swipe of a finger over the cells is no touch of a cell: it '
      'scrolls the rows, or the form the cards lie in, and the cursor stays '
      '(mobile backlog «Гортання в табличній частині», as `DenseTable` Т14)', (
    tester,
  ) async {
    // A tablet: the rows as a table, the grid scrolls them.
    final (_, form) = await _open(
      tester,
      rpc: _wideRpc(rows: 60),
      window: WindowSize.tabletLandscape,
      foldedMenu: true,
    );
    final samples = form.table('samples');
    expect(samples.showsCards, isFalse);
    final before = samples.currentCell;
    final top = samples.row(3).rect.top;
    await samples.swipeOver(2, 'Сорт', const Offset(0, -50));
    expect(samples.row(3).rect.top, lessThan(top), reason: 'the rows moved');
    expect(samples.currentCell, before);
    expect(samples.isEditing, isFalse);
    // A touch after it still edits the cell it touches.
    await samples.touchCell(3, 'Пляшок');
    expect(samples.currentCell.$1, 3);

    // A phone: a finger over a field of the expanded card scrolls the form.
    final (_, phone) = await _open(tester, rpc: _wideRpc(rows: 60));
    final cards = phone.table('samples');
    await cards.expandCard(0);
    final current = cards.currentCell;
    await cards.swipeOver(0, 'Ціна', const Offset(0, -150));
    expect(cards.currentCell, current);
    expect(cards.isEditing, isFalse);
    expect(cards.expandedRow, 0);
  });

  testWidgets('the way to an error: focusCell(reveal) scrolls the rows to the '
      'cell smoothly, the keys land there at once (request '
      'u6-cell-attention п. 1); without reveal it jumps', (tester) async {
    final (_, form) = await _open(
      tester,
      rpc: _wideRpc(rows: 60),
      window: const Size(1280, 700),
    );
    final samples = form.table('samples');
    expect(samples.showsCards, isFalse);
    await samples.focusCell(55, 'Пляшок', reveal: true);
    expect(samples.currentCell.$1, 55);
    expect(samples.hasFocus, isTrue);
    await samples.pump(const Duration(milliseconds: 120));
    expect(samples.row(55).exists, isFalse, reason: 'still on its way');
    await samples.settle();
    expect(samples.row(55).exists, isTrue);

    await samples.focusCell(2, 'Пляшок');
    await samples.pump();
    expect(samples.row(2).exists, isTrue, reason: 'a jump');
  });
}
