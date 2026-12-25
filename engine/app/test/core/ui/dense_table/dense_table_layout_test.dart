// The rows of a `DenseTable` as cards:
// * «auto»: cards in a phone window for a table that opens its rows (a journal,
//   a list, a picker); a data panel stays a table, and so does every table
//   wider than a phone;
// * what a card shows comes from the columns alone (a journal of made-up
//   columns, a synthetic table of 22 columns): the essential columns name the
//   row, the amount is on the right, an icon column is the state;
// * the gestures of the table apply: a touch opens, a long press opens the
//   menu, the mouse selects and a double click opens;
// * «Сортувати» and «Таблиця / Картки» are over the cards; the choice is kept
//   on the device under the id of the table, and switching keeps the row.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';

typedef _Doc = ({
  String state,
  String date,
  String number,
  String type,
  String party,
  String total,
});

const _docs = <_Doc>[
  (
    state: 'Проведено',
    date: '25.11.2026',
    number: 'РН-000027',
    type: 'Видаткова накладна',
    party: 'ТОВ «Бета»',
    total: '610,00',
  ),
  (
    state: 'Чернетка',
    date: '24.11.2026',
    number: 'РН-000026',
    type: 'Видаткова накладна',
    party: 'ТОВ «Гамма»',
    total: '1 200,00',
  ),
  (
    state: 'Проведено',
    date: '20.11.2026',
    number: 'ПН-000011',
    type: 'Прибуткова накладна',
    party: 'ФОП Дельта',
    total: '75,50',
  ),
];

/// The columns of a journal, as a page of a module may build them: the
/// state is an icon, the date, the number, the counterparty and the
/// amount are essential.
List<GridColumn<_Doc>> _journal() => [
  GridColumn(
    id: 'state',
    role: ColumnRole.mark,
    label: '',
    title: 'Стан',
    value: (d) => d.state,
    essential: true,
    builder: (_, d) =>
        Icon(d.state == 'Проведено' ? DsIcons.check : DsIcons.write, size: 16),
  ),
  GridColumn(
    id: 'date',
    role: ColumnRole.date,
    label: 'Дата',
    value: (d) => d.date,
    essential: true,
  ),
  GridColumn(
    role: ColumnRole.code,
    label: 'Номер',
    value: (d) => d.number,
    essential: true,
    id: 'number',
  ),
  GridColumn(id: 'type', label: 'Вид документа', value: (d) => d.type, flex: 3),
  GridColumn(
    id: 'party',
    label: 'Контрагент',
    value: (d) => d.party,
    flex: 3,
    essential: true,
  ),
  GridColumn(
    role: ColumnRole.amount,
    label: 'Сума',
    value: (d) => d.total,
    essential: true,
    id: 'total',
  ),
];

class _Pumped {
  _Pumped(this.table, this.store);
  final DenseTableHarness table;
  final MemoryKeyValueStore store;
}

Future<_Pumped> _pump(
  WidgetTester tester, {
  Size window = WindowSize.phone,
  List<String>? heard,
  bool opens = true,
  List<GridColumn<_Doc>>? columns,
  Map<String, String> store = const {},
  GridLayout layout = GridLayout.auto,
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final kv = MemoryKeyValueStore(store);
  final rpc = FakeRpc()..onValue('ui.prefs.set', {'ok': true});
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(kv),
      ],
      child: MaterialApp(
        theme: AppTheme.of(),
        builder: (context, child) => InputModeScope(child: child!),
        home: Scaffold(
          // A new table each time: its choice is read from this store.
          key: UniqueKey(),
          body: DenseTable<_Doc>(
            key: const Key('grid'),
            rows: _docs,
            rowKey: (d) => d.number,
            sortPrefsId: 'journal.test',
            layout: layout,
            onActivate: opens
                ? (_, d) => heard?.add('відкрити ${d.number}')
                : null,
            onContextMenu: (_, d, _, _) => heard?.add('меню ${d.number}'),
            columns: columns ?? _journal(),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return _Pumped(
    ScreenHarness(tester).byKey(DenseTableHarness.kind, const Key('grid')),
    kv,
  );
}

void main() {
  testWidgets('auto: cards in a phone window for a table that opens its '
      'rows; a panel of data and a wider window keep the table', (
    tester,
  ) async {
    expect((await _pump(tester)).table.showsCards, isTrue);
    expect((await _pump(tester, opens: false)).table.showsCards, isFalse);
    expect(
      (await _pump(
        tester,
        opens: false,
        layout: GridLayout.cards,
      )).table.showsCards,
      isTrue,
    );
    expect(
      (await _pump(tester, window: WindowSize.tablet)).table.showsCards,
      isFalse,
    );
    expect(
      (await _pump(tester, window: const Size(1280, 700))).table.showsCards,
      isFalse,
    );
  });

  testWidgets('a card of a journal is made of its columns: the number and '
      'the date title it, the amount stands on the right, the counterparty '
      'makes the second line, the icon column is the state', (tester) async {
    final table = (await _pump(tester)).table;
    final card = table.card(0);
    expect(card.title, '25.11.2026 · РН-000027');
    expect(card.amount, '610,00');
    expect(card.detail, 'ТОВ «Бета»');
    expect(card.hasStatus, isTrue);
    expect(table.card(1).amount, '1 200,00');
    // The card parts keep the addresses of the table cells.
    expect(table.hasId('grid:journal.test/0/number'), isTrue);
    expect(table.hasId('grid:journal.test/1/total'), isTrue);
  });

  testWidgets('a synthetic table of 22 columns: no essential column — the '
      'first text titles the card, the last number is the amount, three '
      'more make the second line', (tester) async {
    final table = (await _pump(
      tester,
      columns: [
        for (var i = 0; i < 20; i++)
          GridColumn<_Doc>(
            id: 'col$i',
            label: 'Колонка $i',
            value: (d) => '${d.number}·$i',
          ),
        GridColumn(
          id: 'total',
          role: ColumnRole.amount,
          label: 'Сума',
          value: (d) => d.total,
        ),
        GridColumn(id: 'type', label: 'Примітка', value: (d) => d.type),
      ],
    )).table;
    final card = table.card(2);
    expect(card.title, 'ПН-000011·0');
    expect(card.amount, '75,50');
    expect(card.detail, 'ПН-000011·1 · ПН-000011·2 · ПН-000011·3');
    // The columns not on the card are still the table's: the harness reads them
    // all, as in the table.
    expect(table.cell(2, 'Колонка 17').text, 'ПН-000011·17');
  });

  testWidgets('the gestures are the table\'s: a touch opens, a long press '
      'opens the menu, the mouse selects and a double click opens', (
    tester,
  ) async {
    final heard = <String>[];
    final table = (await _pump(tester, heard: heard)).table;
    await table.row(1).touch();
    expect(table.selectedIndex, 1);
    expect(heard, ['відкрити РН-000026']);
    await table.row(2).touchAndHold();
    expect(table.selectedIndex, 2);
    expect(heard.last, 'меню ПН-000011');
    heard.clear();
    await table.row(0).click();
    expect(table.selectedIndex, 0);
    expect(heard, isEmpty);
    await table.row(0).open();
    expect(heard, ['відкрити РН-000027']);
    await table.row(1).quickDoubleClick();
    expect(heard.last, 'відкрити РН-000026');
  });

  testWidgets('«Сортувати» over the cards sorts like a header; the switch '
      '«Таблиця / Картки» keeps the row and the sort, the choice is kept on '
      'the device', (tester) async {
    final p = await _pump(tester, window: const Size(1280, 700));
    final table = p.table;
    expect(table.showsCards, isFalse);

    // On the desktop the table itself has no switch: the host shows it
    // (`ListBuilder`); a user who chose cards gets them from the store.
    final cards = await _pump(
      tester,
      window: const Size(1280, 700),
      store: {GridLayoutChoice.storeKey('journal.test'): 'cards'},
    );
    expect(cards.table.showsCards, isTrue);
    await cards.table.select(1);
    await cards.table.sortBy('Сума');
    expect(cards.table.cardsSortButton.text, contains('За «Сума»'));
    expect(cards.table.columnTexts('Сума'), ['75,50', '610,00', '1 200,00']);
    final selected = cards.table.selectedIndex;

    await cards.table.layoutToggle.table();
    expect(cards.table.showsCards, isFalse);
    expect(cards.table.selectedIndex, selected);
    expect(cards.table.sort, const GridSort('Сума'));
    expect(
      cards.store.getString(GridLayoutChoice.storeKey('journal.test')),
      isNull,
    );
  });
}
