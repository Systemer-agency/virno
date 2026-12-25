// Sorting of DenseTable.
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/grid_sort.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import 'dense_table_sort_harness.dart';
import '../ds/gallery_harness.dart';

typedef Row3 = ({String name, String amount, String date});

const _rows = <Row3>[
  (name: 'Ґудзик', amount: '1 200,50', date: '05.03.2025'),
  (name: 'Гвинт', amount: '20 000,00', date: '01.03.2025'),
  (name: 'Єнот', amount: '', date: '31.12.2024'),
  (name: 'Евкаліпт', amount: '-5,00', date: '15.02.2025'),
  (name: 'Їжак', amount: '300,00', date: ''),
  (name: 'Іриска', amount: '9,99', date: '01.01.2026'),
  (name: 'Иней', amount: '20000.01', date: '02.03.2025'),
];

/// Rows with equal names and amounts: a second key decides.
const _ties = <Row3>[
  (name: 'Б', amount: '10,00', date: '02.01.2026'),
  (name: 'А', amount: '20,00', date: '01.01.2026'),
  (name: 'В', amount: '10,00', date: '01.01.2026'),
  (name: 'А', amount: '10,00', date: '03.01.2026'),
];

List<GridColumn<Row3>> _columns({bool withKeys = false}) => [
  GridColumn(
    id: 'name',
    label: 'Назва',
    value: (r) => r.name,
    sortKey: withKeys ? 'name' : null,
  ),
  GridColumn(
    id: 'amount',
    role: ColumnRole.amount,
    label: 'Сума',
    value: (r) => r.amount,
    sortKey: withKeys ? 'total' : null,
  ),
  GridColumn(
    id: 'date',
    role: ColumnRole.date,
    label: 'Дата',
    value: (r) => r.date,
  ),
  GridColumn(
    id: 'mark',
    role: ColumnRole.mark,
    label: '',
    value: (_) => '',
    builder: (_, _) => const Icon(DsIcons.tick, size: 14),
  ),
];

/// What a test set up: the fake server and the browser cache.
class _Setup {
  _Setup(this.rpc, this.store);
  final FakeRpc rpc;
  final MemoryKeyValueStore store;
}

Future<_Setup> _pump(
  WidgetTester tester,
  Widget table, {
  Map<String, String> store = const {},
  Map<ShortcutActivator, Intent>? shortcuts,
}) async {
  tester.view.physicalSize = const Size(1200, 700);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final rpc = FakeRpc()..onValue('ui.prefs.set', {'ok': true});
  final kv = MemoryKeyValueStore(store);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(kv),
      ],
      child: MaterialApp(
        theme: AppTheme.of(),
        shortcuts: shortcuts,
        home: Scaffold(body: table),
      ),
    ),
  );
  await tester.pump();
  return _Setup(rpc, kv);
}

DenseTableHarness _table(WidgetTester tester) =>
    ScreenHarness(tester).first(DenseTableHarness.kind);

/// Names in the displayed order (top to bottom).
List<String> _shownNames(WidgetTester tester) =>
    _table(tester).shownTexts('Назва');

Future<void> _tapHeader(WidgetTester tester, String label) =>
    _table(tester).sortBy(label);

/// How many sort arrows [icon] the screen shows.
int _arrows(WidgetTester tester, IconData icon) =>
    ScreenHarness(tester).countIcon(icon);

void main() {
  group('compareUk', () {
    test('Ukrainian alphabet: Ґ after Г, Є after Е, І/Ї after И', () {
      final words = ['Ї', 'Г', 'Є', 'И', 'Ґ', 'І', 'Е', 'Й', 'Д'];
      words.sort(compareUk);
      expect(words, ['Г', 'Ґ', 'Д', 'Е', 'Є', 'И', 'І', 'Ї', 'Й']);
    });

    test('case-insensitive, apostrophe ignored, digits and Latin first', () {
      final words = ['ясен', 'Абрикос', "м'ята", 'мята2', 'Zeta', '10 кг'];
      words.sort(compareUk);
      expect(words, ['10 кг', 'Zeta', 'Абрикос', "м'ята", 'мята2', 'ясен']);
      expect(compareUk('абв', 'АБВ'), isNot(0)); // total order
      expect(compareUk('абв', 'абв'), 0);
    });

    // The same order as the server's `uk_sort_key` (catalog.list {orderBy}):
    // every non-letter, «№» too, sorts before the alphabet.
    test('«№» and other signs before the letters, as on the server', () {
      final words = [
        'Договір поставки № П-1',
        'Договір № З-1',
        'Договір закупівлі № З-1',
        'Договір — оренда',
      ];
      words.sort(compareUk);
      expect(words, [
        'Договір — оренда',
        'Договір № З-1',
        'Договір закупівлі № З-1',
        'Договір поставки № П-1',
      ]);
      expect(compareUk('ё', 'е'), greaterThan(0));
      expect(compareUk('ё', 'є'), lessThan(0));
    });

    test('a prefix sorts before the longer word', () {
      expect(compareUk('ТОВ', 'ТОВ «Альфа»'), lessThan(0));
    });
  });

  group('sort values', () {
    test('numbers with decimal comma, spaces and a minus are numeric', () {
      final v = sortValuesOfTexts([
        '1 200,50',
        '20000.00',
        '-5,00',
        '',
        '9,99',
      ]);
      final order = sortedOrder(v.length, (i) => v[i]);
      expect(order, [2, 4, 0, 1, 3]); // −5, 9.99, 1200.5, 20000, empty
    });

    test('dd.MM.yyyy dates sort chronologically, empty last', () {
      final v = sortValuesOfTexts([
        '05.03.2025',
        '',
        '31.12.2024',
        '01.01.2026',
      ]);
      expect(sortedOrder(v.length, (i) => v[i]), [2, 0, 3, 1]);
      expect(sortedOrder(v.length, (i) => v[i], ascending: false), [
        3,
        0,
        2,
        1,
      ]);
    });

    test('stable for equal values', () {
      final v = ['б', 'а', 'б', 'а'];
      expect(sortedOrder(4, (i) => v[i]), [1, 3, 0, 2]);
      expect(sortedOrder(4, (i) => v[i], ascending: false), [0, 2, 1, 3]);
    });

    test('GridSort cycles ascending → descending → none', () {
      var s = GridSort.cycle(null, 'total');
      expect(s, const GridSort('total'));
      s = GridSort.cycle(s, 'total');
      expect(s, const GridSort('total', ascending: false));
      expect(GridSort.cycle(s, 'total'), isNull);
      // Another column: the old key follows it; one key in a server-sorted
      // table.
      expect(
        GridSort.cycle(s, 'name'),
        const GridSort('name', then: [GridSortKey('total', ascending: false)]),
      );
      expect(GridSort.cycle(s, 'name', single: true), const GridSort('name'));
      expect(
        GridSort.fromJson(const GridSort('x', ascending: false).toJson()),
        const GridSort('x', ascending: false),
      );
    });
  });

  group('client mode (default)', () {
    testWidgets('header click: ascending, descending, default order', (
      tester,
    ) async {
      await _pump(tester, DenseTable<Row3>(columns: _columns(), rows: _rows));
      final original = [for (final r in _rows) r.name];
      expect(_shownNames(tester), original);

      await _tapHeader(tester, 'Назва');
      expect(_shownNames(tester), [
        'Гвинт',
        'Ґудзик',
        'Евкаліпт',
        'Єнот',
        'Иней',
        'Іриска',
        'Їжак',
      ]);
      expect(_arrows(tester, DsIcons.arrowUp), 1);

      await _tapHeader(tester, 'Назва');
      expect(_shownNames(tester).first, 'Їжак');
      expect(_arrows(tester, DsIcons.arrowDown), 1);

      await _tapHeader(tester, 'Назва');
      expect(_shownNames(tester), original);
      expect(_arrows(tester, DsIcons.arrowUp), 0);
      expect(_arrows(tester, DsIcons.arrowDown), 0);
    });

    // As successive sorts in a spreadsheet
    testWidgets('a click on another column keeps the order of ties', (
      tester,
    ) async {
      await _pump(tester, DenseTable<Row3>(columns: _columns(), rows: _ties));
      final table = _table(tester);
      await _tapHeader(tester, 'Назва');
      expect(table.shownTexts('Дата'), [
        '01.01.2026', // А 20
        '03.01.2026', // А 10
        '02.01.2026', // Б
        '01.01.2026', // В
      ]);
      expect(table.sortRank('Назва'), isNull); // one key: no number

      await _tapHeader(tester, 'Сума');
      // 10,00: А, Б, В, in the order of the names; then 20,00.
      expect(_shownNames(tester), ['А', 'Б', 'В', 'А']);
      expect(table.shownTexts('Дата').first, '03.01.2026');
      expect(table.sort, const GridSort('Сума', then: [GridSortKey('Назва')]));
      expect(table.sortRank('Сума'), 1);
      expect(table.sortRank('Назва'), 2);
      expect(table.sortRank('Дата'), isNull);
      // Two arrows in the headers (cards have none).
      if (!table.showsCards) expect(_arrows(tester, DsIcons.arrowUp), 2);

      // The first key is reversed and then dropped; the names stay.
      await _tapHeader(tester, 'Сума');
      expect(_shownNames(tester), ['А', 'А', 'Б', 'В']);
      await _tapHeader(tester, 'Сума');
      expect(table.sort, const GridSort('Назва'));
      expect(table.sortRank('Назва'), isNull);
    });

    testWidgets('Shift+click adds the next key, turns it, drops it', (
      tester,
    ) async {
      await _pump(tester, DenseTable<Row3>(columns: _columns(), rows: _ties));
      final table = _table(tester);
      await _tapHeader(tester, 'Сума');
      expect(_shownNames(tester), ['Б', 'В', 'А', 'А']);

      await table.sortByAdding('Назва');
      expect(_shownNames(tester), ['А', 'Б', 'В', 'А']);
      expect(table.sort, const GridSort('Сума', then: [GridSortKey('Назва')]));
      expect((table.sortRank('Сума'), table.sortRank('Назва')), (1, 2));

      await table.sortByAdding('Назва');
      expect(_shownNames(tester), ['В', 'Б', 'А', 'А']);
      expect(table.sort!.keyOf('Назва')!.ascending, isFalse);
      expect(table.sortRank('Назва'), 2);

      await table.sortByAdding('Назва');
      expect(table.sort, const GridSort('Сума'));
      expect(_shownNames(tester), ['Б', 'В', 'А', 'А']);
    });

    testWidgets('the number of a key stays in the padding of the header', (
      tester,
    ) async {
      await _pump(tester, DenseTable<Row3>(columns: _columns(), rows: _ties));
      final table = _table(tester);
      await _tapHeader(tester, 'Назва');
      await _tapHeader(tester, 'Сума');
      // A number column: the arrow before the label, the number left of it.
      final sum = table.headerLabel('Сума');
      expect(
        sum.arrow.rankRect!.right,
        lessThanOrEqualTo(sum.arrow.rect.right),
      );
      expect(sum.labelText.rect.left, greaterThan(sum.arrow.rect.left));
      expect(sum.isCut, isFalse);
      final name = table.headerLabel('Назва');
      expect(name.arrow.rankRect!.left, greaterThan(name.labelText.rect.right));
      expect(name.isCut, isFalse);
    }, skip: tableLayoutOnly);

    testWidgets('several keys are stored and restored', (tester) async {
      final h = await _pump(
        tester,
        DenseTable<Row3>(
          columns: _columns(),
          rows: _ties,
          sortPrefsId: 'test.list',
        ),
      );
      await _tapHeader(tester, 'Назва');
      await _tapHeader(tester, 'Сума');
      expect(h.rpc.lastParams('ui.prefs.set'), {
        'values': {
          'sort.test.list': {
            'key': 'Сума',
            'asc': true,
            'then': [
              {'key': 'Назва', 'asc': true},
            ],
          },
        },
      });
      await _pump(
        tester,
        DenseTable<Row3>(
          key: UniqueKey(),
          columns: _columns(),
          rows: _ties,
          sortPrefsId: 'test.list',
        ),
        store: {
          'ui.pref.sort.test.list': h.store.getString(
            'ui.pref.sort.test.list',
          )!,
        },
      );
      expect(_shownNames(tester), ['А', 'Б', 'В', 'А']);
      expect(_table(tester).sortRank('Назва'), 2);
    });

    testWidgets('Ctrl+F6 with Shift adds the next key', (tester) async {
      await _pump(
        tester,
        DenseTable<Row3>(columns: _columns(), rows: _ties, autofocus: true),
      );
      await _tapHeader(tester, 'Сума');
      final screen = ScreenHarness(tester);
      await _table(tester).focus();
      await screen.keys.sortMenu();
      expect(screen, showsText('Сортувати за… (Shift — наступним ключем)'));
      await MenuHarness(tester).entry('Назва').shiftTap();
      expect(
        _table(tester).sort,
        const GridSort('Сума', then: [GridSortKey('Назва')]),
      );
      expect(_shownNames(tester), ['А', 'Б', 'В', 'А']);

      // Without Shift: the first key, the old ones follow.
      await screen.keys.sortMenu();
      await MenuHarness(tester).entry('Дата').tap();
      expect(
        _table(tester).sort,
        const GridSort(
          'Дата',
          then: [GridSortKey('Сума'), GridSortKey('Назва')],
        ),
      );
      expect(_shownNames(tester), ['В', 'А', 'Б', 'А']);
    });

    testWidgets('amounts sort as numbers with the empty one last', (
      tester,
    ) async {
      await _pump(tester, DenseTable<Row3>(columns: _columns(), rows: _rows));
      await _tapHeader(tester, 'Сума');
      expect(_shownNames(tester), [
        'Евкаліпт', // −5,00
        'Іриска', // 9,99
        'Їжак', // 300,00
        'Ґудзик', // 1 200,50
        'Гвинт', // 20 000,00
        'Иней', // 20000.01
        'Єнот', // empty
      ]);
      await _tapHeader(tester, 'Сума');
      expect(_shownNames(tester).first, 'Иней');
      expect(_shownNames(tester).last, 'Єнот'); // empty stays last
    });

    testWidgets('dates sort chronologically', (tester) async {
      await _pump(tester, DenseTable<Row3>(columns: _columns(), rows: _rows));
      await _tapHeader(tester, 'Дата');
      expect(_shownNames(tester), [
        'Єнот',
        'Евкаліпт',
        'Гвинт',
        'Иней',
        'Ґудзик',
        'Іриска',
        'Їжак',
      ]);
    });

    testWidgets('selection follows the row; indices stay those of rows', (
      tester,
    ) async {
      final activated = <(int, String)>[];
      await _pump(
        tester,
        DenseTable<Row3>(
          columns: _columns(),
          rows: _rows,
          autofocus: true,
          onActivate: (i, r) => activated.add((i, r.name)),
        ),
      );
      final table = _table(tester);
      await table.select(2); // «Єнот»
      await _tapHeader(tester, 'Назва');
      expect(table.selectedIndex, 2);
      expect(table.selectedText('Назва'), 'Єнот');

      // ↓ moves in the displayed order: Єнот → Иней (index 6).
      await table.focus();
      await table.keys.send(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect(table.selectedText('Назва'), 'Иней');
      await table.keys.send(LogicalKeyboardKey.enter);
      expect(activated, [(6, 'Иней')]);

      // Home / End go to the first / last displayed row.
      await table.keys.send(LogicalKeyboardKey.home);
      await tester.pump();
      expect(table.selectedText('Назва'), 'Гвинт');
      await table.keys.send(LogicalKeyboardKey.end);
      await tester.pump();
      expect(table.selectedText('Назва'), 'Їжак');
    });

    testWidgets('an icon column without a label is not sortable', (
      tester,
    ) async {
      await _pump(tester, DenseTable<Row3>(columns: _columns(), rows: _rows));
      final table = _table(tester);
      expect(
        table,
        showsTooltip(
          'Сортувати за «Назва» (клацання — ↑/↓, '
          'Shift+клацання — наступним ключем)',
        ),
      );
      expect(
        table,
        hidesTooltip(
          'Сортувати за «» (клацання — ↑/↓, '
          'Shift+клацання — наступним ключем)',
        ),
      );
    }, skip: tableLayoutOnly);

    testWidgets('sortable: false keeps the header inert', (tester) async {
      await _pump(
        tester,
        DenseTable<Row3>(
          columns: [
            GridColumn(
              id: 'name',
              label: 'Назва',
              value: (r) => r.name,
              sortable: false,
            ),
          ],
          rows: _rows,
        ),
      );
      await _tapHeader(tester, 'Назва');
      expect(_shownNames(tester), [for (final r in _rows) r.name]);
    });

    testWidgets('sortValue overrides the text', (tester) async {
      await _pump(
        tester,
        DenseTable<Row3>(
          columns: [
            GridColumn(
              id: 'name',
              label: 'Назва',
              value: (r) => r.name,
              // By the length of the name, then the alphabet (stable).
              sortValue: (r) => r.name.length,
            ),
          ],
          rows: _rows,
        ),
      );
      await _tapHeader(tester, 'Назва');
      expect(_shownNames(tester).take(2), ['Єнот', 'Їжак']);
    });

    testWidgets('the sort is stored in ui.prefs and restored', (tester) async {
      final h = await _pump(
        tester,
        DenseTable<Row3>(
          columns: _columns(),
          rows: _rows,
          sortPrefsId: 'test.list',
        ),
      );
      await _tapHeader(tester, 'Сума');
      await _tapHeader(tester, 'Сума');
      expect(h.rpc.lastParams('ui.prefs.set'), {
        'values': {
          'sort.test.list': {'key': 'Сума', 'asc': false},
        },
      });
      expect(h.store.getString('ui.pref.sort.test.list'), isNotNull);

      // A new table (after F5) with the same browser cache.
      await _pump(
        tester,
        DenseTable<Row3>(
          key: UniqueKey(),
          columns: _columns(),
          rows: _rows,
          sortPrefsId: 'test.list',
        ),
        store: {
          'ui.pref.sort.test.list': h.store.getString(
            'ui.pref.sort.test.list',
          )!,
        },
      );
      expect(_shownNames(tester).first, 'Иней');
      expect(_arrows(tester, DsIcons.arrowDown), 1);
    });

    testWidgets('Ctrl+F6 opens «Сортувати за…»', (tester) async {
      await _pump(
        tester,
        DenseTable<Row3>(columns: _columns(), rows: _rows, autofocus: true),
      );
      final screen = ScreenHarness(tester);
      await screen.keys.sortMenu();
      expect(screen, showsText('Сортувати за… (Shift — наступним ключем)'));
      await MenuHarness(tester).entry('Дата').tap();
      expect(_shownNames(tester).first, 'Єнот');
      expect(_table(tester).sort, const GridSort('Дата'));
    });

    testWidgets('↓ and Enter walk the Ctrl+F6 menu with the keys of the web '
        'too (ArrowMenu)', (tester) async {
      await _pump(
        tester,
        DenseTable<Row3>(columns: _columns(), rows: _rows, autofocus: true),
        shortcuts: webShortcuts,
      );
      final screen = ScreenHarness(tester);
      await screen.keys.sortMenu();
      // The title is not an entry: «Назва», «Сума», «Дата».
      await screen.keys.arrowDown();
      await screen.keys.arrowDown();
      await screen.keys.arrowDown();
      await screen.keys.enter();
      expect(_table(tester).sort, const GridSort('Дата'));
    });

    testWidgets('an icon column with a server key is named by its title '
        'in the Ctrl+F6 menu', (tester) async {
      await _pump(
        tester,
        DenseTable<Row3>(
          columns: [
            ..._columns(withKeys: true),
            GridColumn(
              id: 'status',
              role: ColumnRole.code,
              label: '',
              value: (r) => r.date,
              sortKey: 'status',
              title: 'Стан',
            ),
          ],
          rows: _rows,
          autofocus: true,
          onSortChanged: (_) {},
        ),
      );
      final screen = ScreenHarness(tester);
      await screen.keys.sortMenu();
      expect(screen, showsText('Стан'));
      final items = screen.all(WidgetHarness.ofType<PopupMenuItem<String>>());
      // «Сортувати за…», «Назва», «Сума», «Стан», and no empty item.
      expect(items, hasLength(4));
    });

    testWidgets('a truncated cell shows its full text on hover', (
      tester,
    ) async {
      const long = 'Вхідна податкова накладна від постачальника послуг';
      await _pump(
        tester,
        SizedBox(
          width: 300,
          child: DenseTable<String>(
            columns: [
              // words: a long one is cut and whole on hover
              GridColumn(id: 'kind', label: 'Вид', value: (s) => s),
              GridColumn(
                id: 'code',
                role: ColumnRole.code,
                label: 'Код',
                value: (s) => 'A',
              ),
            ],
            rows: const [long],
          ),
        ),
      );
      final table = _table(tester);
      expect(table.cell(0, 'Вид').tooltip, long);
      expect(table, showsTooltip(long));
      expect(table, hidesTooltip('A')); // fits — no tooltip
    }, skip: tableLayoutOnly);
  });

  group('column widths', () {
    testWidgets('dragging a header edge resizes the column and is stored', (
      tester,
    ) async {
      final h = await _pump(
        tester,
        DenseTable<Row3>(
          columns: _columns(),
          rows: _rows,
          sortPrefsId: 'test.widths',
        ),
      );
      final table = _table(tester);
      double nameWidth() => table.headerLabel('Назва').size.width;
      double amountLeft() => table.headerLabel('Сума').rect.left;
      final handle = table.resizeHandle('Назва');
      final before = amountLeft();
      await handle.dragBy(const Offset(-120, 0));
      // «Назва» became a fixed narrower column; the next one moved left.
      expect(amountLeft(), lessThan(before));
      expect(nameWidth(), greaterThan(0));
      final saved = h.rpc.lastParams('ui.prefs.set')['values']! as Map;
      // Kept under the id of the column, not its label.
      expect((saved['cols.test.widths'] as Map).containsKey('name'), isTrue);

      // A double click restores the default width.
      await handle.doubleTap();
      expect(amountLeft(), closeTo(before, 1));
    }, skip: tableLayoutOnly);

    testWidgets('stored widths are applied on start', (tester) async {
      await _pump(
        tester,
        DenseTable<Row3>(
          columns: _columns(),
          rows: _rows,
          sortPrefsId: 'test.widths',
        ),
        store: {'ui.pref.cols.test.widths': '{"name": 150, "amount": 100}'},
      );
      final table = _table(tester);
      final name = table.headerLabel('Назва').rect.left;
      final date = table.headerLabel('Дата').rect.left;
      // «Назва» 150 px + «Сума» 100 px before «Дата».
      expect(date - name, closeTo(250, 1));
    }, skip: tableLayoutOnly);

    // The lines of a bank statement, the steps of the closing: a table nobody
    // sorts on the server has only a name in the semantics tree and must still
    // keep its widths after the page is closed.
    testWidgets('a table with a semantic id alone keeps its widths too', (
      tester,
    ) async {
      Widget lines(Key key) => DenseTable<Row3>(
        key: key,
        columns: _columns(),
        rows: _rows,
        semanticsId: 'test.lines',
      );
      final h = await _pump(tester, lines(const Key('first')));
      await _table(tester).resizeHandle('Назва').dragBy(const Offset(-120, 0));
      final saved = h.rpc.lastParams('ui.prefs.set')['values']! as Map;
      expect(saved.keys, ['cols.test.lines']);
      final left = _table(tester).headerLabel('Сума').rect.left;

      // the page opened again
      await _pump(
        tester,
        lines(const Key('second')),
        store: {
          'ui.pref.cols.test.lines': h.store.getString(
            'ui.pref.cols.test.lines',
          )!,
        },
      );
      expect(_table(tester).headerLabel('Сума').rect.left, closeTo(left, 1));
    }, skip: tableLayoutOnly);
  });

  group('server mode', () {
    testWidgets('only columns with sortKey sort; the page reloads', (
      tester,
    ) async {
      final changes = <GridSort?>[];
      var rows = _rows;
      GridSort? sort;
      late StateSetter setOuter;
      await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) {
            setOuter = setState;
            return DenseTable<Row3>(
              columns: _columns(withKeys: true),
              rows: rows,
              sort: sort,
              rowKey: (r) => r.name,
              sortPrefsId: 'journal.all',
              onSortChanged: changes.add,
            );
          },
        ),
      );
      // «Дата» has no sortKey: no sorting in server mode.
      await _tapHeader(tester, 'Дата');
      expect(changes, isEmpty);

      await _table(tester).select(1); // «Гвинт»
      await _tapHeader(tester, 'Сума');
      expect(changes, [const GridSort('total')]);
      // The table does not reorder by itself.
      expect(_shownNames(tester), [for (final r in _rows) r.name]);

      // The page reloads the rows in the server order (descending names).
      setOuter(() {
        sort = changes.last;
        rows = [..._rows]..sort((a, b) => compareUk(b.name, a.name));
      });
      await tester.pump();
      expect(_arrows(tester, DsIcons.arrowUp), 1);
      expect(_table(tester).selectedText('Назва'), 'Гвинт');
      expect(_table(tester).selectedIndex, rows.indexOf(_rows[1]));
    });

    testWidgets('one key only: Shift+click sorts as a click does', (
      tester,
    ) async {
      final changes = <GridSort?>[];
      GridSort? sort = const GridSort(
        'total',
        then: [GridSortKey('name')], // a stored client sort of the same id
      );
      late StateSetter setOuter;
      await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) {
            setOuter = setState;
            return DenseTable<Row3>(
              columns: _columns(withKeys: true),
              rows: _rows,
              sort: sort,
              onSortChanged: (s) {
                changes.add(s);
                setOuter(() => sort = s);
              },
            );
          },
        ),
      );
      final table = _table(tester);
      expect(table.sort, const GridSort('total'));
      expect(table.sortRank('Сума'), isNull);
      expect(table.sort!.keyOf('name'), isNull);

      await table.sortByAdding('Назва');
      expect(changes.last, const GridSort('name'));
      await _tapHeader(tester, 'Назва');
      expect(changes.last, const GridSort('name', ascending: false));
      await _tapHeader(tester, 'Назва');
      expect(changes.last, isNull);
    });

    testWidgets('readGridSort returns the stored server sort', (tester) async {
      GridSort? read;
      await _pump(
        tester,
        Consumer(
          builder: (context, ref, _) {
            read = readGridSort(ref, 'journal.all');
            return const SizedBox();
          },
        ),
        store: {'ui.pref.sort.journal.all': '{"key":"total","asc":false}'},
      );
      expect(read, const GridSort('total', ascending: false));
    });
  });
}
