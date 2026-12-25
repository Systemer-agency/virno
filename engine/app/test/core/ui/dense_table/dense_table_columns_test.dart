// The user's choice of DenseTable columns: which columns show and in what
// order, from the keyboard and the mouse, kept per user in `ui.prefs`, with
// «Типові налаштування».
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
import '../columns_dialog/columns_dialog_harness.dart';
import '../ds/gallery_harness.dart';
import 'dense_table_sort_harness.dart';

typedef _Doc = ({String date, String number, String party, String sum});

const _docs = <_Doc>[
  (date: '15.03.2026', number: 'РН-000012', party: 'ТОВ «Альфа»', sum: '10,00'),
  (date: '16.03.2026', number: 'РН-000013', party: 'ТОВ «Бета»', sum: '20,00'),
];

List<GridColumn<_Doc>> _columns() => [
  GridColumn(
    role: ColumnRole.mark,
    id: 'state',
    label: '',
    title: 'Стан',
    value: (_) => '',
    builder: (_, _) => const Icon(DsIcons.tick, size: 14),
  ),
  GridColumn(
    role: ColumnRole.date,
    id: 'date',
    label: 'Дата',
    value: (d) => d.date,
  ),
  GridColumn(
    role: ColumnRole.code,
    id: 'number',
    label: 'Номер',
    value: (d) => d.number,
  ),
  GridColumn(id: 'party', label: 'Контрагент', value: (d) => d.party),
  GridColumn(
    role: ColumnRole.amount,
    id: 'total',
    label: 'Сума',
    value: (d) => d.sum,
  ),
  GridColumn(
    id: 'changedBy',
    label: 'Змінив',
    value: (_) => 'Анна',
    hiddenByDefault: true,
  ),
];

const _prefKey = 'view.test.docs';

class _Setup {
  _Setup(this.rpc, this.store);
  final FakeRpc rpc;
  final MemoryKeyValueStore store;

  /// The last value of [key] sent to `ui.prefs.set` (`null`: removed); [sent]
  /// says whether it was sent at all.
  ({bool sent, Object? value}) lastSet(String key) {
    for (final p in rpc.paramsOf('ui.prefs.set').reversed) {
      final values = p['values'];
      if (values is Map && values.containsKey(key)) {
        return (sent: true, value: values[key]);
      }
    }
    return (sent: false, value: null);
  }
}

Future<_Setup> _pump(
  WidgetTester tester, {
  List<_Doc> rows = _docs,
  Map<String, String> store = const {},
  String? columnsPrefsId = 'test.docs',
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
        builder: (context, child) => InputModeScope(child: child!),
        home: Scaffold(
          body: DenseTable<_Doc>(
            key: const Key('grid'),
            rows: rows,
            rowKey: (d) => d.number,
            autofocus: true,
            layout: GridLayout.table,
            columnsPrefsId: columnsPrefsId,
            columns: _columns(),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return _Setup(rpc, kv);
}

DenseTableHarness _table(WidgetTester tester) =>
    ScreenHarness(tester).byKey(DenseTableHarness.kind, const Key('grid'));

ActionMenuHarness _menu(WidgetTester tester) =>
    ScreenHarness(tester).first(ActionMenuHarness.kind);

ColumnsDialogHarness _dialog(WidgetTester tester) =>
    ScreenHarness(tester).first(ColumnsDialogHarness.kind);

/// Shift+F10 → «Колонки…» from the keyboard alone.
Future<ColumnsDialogHarness> _openColumnsByKeys(WidgetTester tester) async {
  await _table(tester).openMenuByKeys();
  await _menu(tester).chooseExtraByKeys(DenseTableState.columnsEntryId);
  return _dialog(tester);
}

void main() {
  testWidgets('by default the table shows its columns in its order, without '
      'the ones hidden by default', (tester) async {
    await _pump(tester);
    expect(_table(tester).shownNames, [
      'Стан',
      'Дата',
      'Номер',
      'Контрагент',
      'Сума',
    ]);
  });

  testWidgets('Shift+F10 opens the menu of the row with «Колонки…» and '
      '«Типові налаштування» after the copying', (tester) async {
    await _pump(tester);
    await _table(tester).openMenuByKeys();
    final ids = _menu(tester).extraIds;
    expect(ids.last, DenseTableState.columnsDefaultsEntryId);
    expect(ids[ids.length - 2], DenseTableState.columnsEntryId);
    expect(
      _menu(tester).extraTextsOf(DenseTableState.columnsEntryId).first,
      'Колонки…',
    );
  });

  testWidgets('the key of the menu opens the same menu', (tester) async {
    await _pump(tester);
    await _table(tester).openMenuByMenuKey();
    expect(_menu(tester).extraIds, contains(DenseTableState.columnsEntryId));
  });

  testWidgets('without the keyboard choice of columns the menu of a row has '
      'only the copying', (tester) async {
    await _pump(tester, columnsPrefsId: null);
    await _table(tester).openMenuByKeys();
    expect(
      _menu(tester).extraIds,
      isNot(contains(DenseTableState.columnsEntryId)),
    );
  });

  testWidgets('all from the keyboard: hide a column, show a hidden one, move '
      'one, Enter applies and keeps the choice of the person', (tester) async {
    final setup = await _pump(tester);
    final dialog = await _openColumnsByKeys(tester);
    expect(dialog.labels, [
      'Стан',
      'Дата',
      'Номер',
      'Контрагент',
      'Сума',
      'Змінив',
    ]);
    expect(dialog.shownLabels, ['Стан', 'Дата', 'Номер', 'Контрагент', 'Сума']);
    // The cursor is on the first column immediately.
    expect(dialog.current, 'Стан');
    // «Контрагент»: hidden
    await dialog.down(3);
    expect(dialog.current, 'Контрагент');
    await dialog.toggle();
    // «Змінив»: shown and moved up twice, before «Контрагент»
    await dialog.down(2);
    await dialog.toggle();
    await dialog.moveUp();
    await dialog.moveUp();
    expect(dialog.current, 'Змінив');
    expect(dialog.labels, [
      'Стан',
      'Дата',
      'Номер',
      'Змінив',
      'Контрагент',
      'Сума',
    ]);
    await dialog.applyByKey();
    expect(dialog.exists, isFalse);
    final table = _table(tester);
    expect(table.shownNames, ['Стан', 'Дата', 'Номер', 'Змінив', 'Сума']);
    // The keyboard is back in the table.
    expect(table.hasFocus, isTrue);
    final stored = setup.lastSet(_prefKey);
    expect(stored.sent, isTrue);
    expect(stored.value, {
      'order': ['state', 'date', 'number', 'changedBy', 'party', 'total'],
      'hidden': ['party'],
    });
  });

  testWidgets('Alt+↓ moves a column too; Esc closes without a change', (
    tester,
  ) async {
    final setup = await _pump(tester);
    final dialog = await _openColumnsByKeys(tester);
    await dialog.down();
    await dialog.altMoveDown();
    expect(dialog.labels.take(3), ['Стан', 'Номер', 'Дата']);
    await dialog.escape();
    expect(dialog.exists, isFalse);
    expect(_table(tester).shownNames.take(3), ['Стан', 'Дата', 'Номер']);
    expect(setup.lastSet(_prefKey).sent, isFalse);
  });

  testWidgets('the last column shown cannot be hidden', (tester) async {
    await _pump(tester);
    final dialog = await _openColumnsByKeys(tester);
    for (var i = 0; i < 4; i++) {
      await dialog.toggle();
      await dialog.down();
    }
    expect(dialog.shownLabels, ['Сума']);
    expect(dialog.current, 'Сума');
    expect(dialog.canToggle('Сума'), isFalse);
    await dialog.toggle();
    expect(dialog.shownLabels, ['Сума']);
  });

  testWidgets('the mouse: the menu of the header, the boxes and the buttons '
      '«Нижче», «Застосувати»', (tester) async {
    await _pump(tester);
    await _table(tester).openHeaderMenu();
    expect(_menu(tester).extraIds, [
      DenseTableState.columnsEntryId,
      DenseTableState.sortEntryId,
      DenseTableState.columnsDefaultsEntryId,
    ]);
    await _menu(tester).chooseExtra(DenseTableState.columnsEntryId);
    final dialog = _dialog(tester);
    await dialog.clickBox('Змінив');
    // A click on a box puts the cursor on its column; «Нижче» moves the column
    // under the cursor.
    await dialog.list.row(0).select();
    await dialog.downButton.click();
    expect(dialog.labels.take(2), ['Дата', 'Стан']);
    await dialog.applyButton.click();
    expect(_table(tester).shownNames, [
      'Дата',
      'Стан',
      'Номер',
      'Контрагент',
      'Сума',
      'Змінив',
    ]);
  });

  testWidgets('a stored choice is applied on start; a column the choice does '
      'not know keeps its place', (tester) async {
    await _pump(
      tester,
      store: {
        // The choice was made before the table had «Номер».
        'ui.pref.$_prefKey':
            '{"order": ["total", "party", "date", "state", "changedBy"], '
            '"hidden": ["state"]}',
      },
    );
    expect(_table(tester).shownNames, [
      'Сума',
      'Контрагент',
      'Дата',
      'Номер',
      'Змінив',
    ]);
  });

  testWidgets('«Типові налаштування» of the dialog brings back the order, the '
      'columns and the widths of the table', (tester) async {
    final setup = await _pump(
      tester,
      store: {
        'ui.pref.$_prefKey':
            '{"order": ["total", "state", "date", "number", "party", '
            '"changedBy"], "hidden": ["date"]}',
        // The widths are kept by the id of the column.
        'ui.pref.cols.test.docs': '{"total": 200}',
      },
    );
    final table = _table(tester);
    expect(table.shownNames.first, 'Сума');
    expect(table.widthOf('Сума'), closeTo(200, 1));
    final dialog = await _openColumnsByKeys(tester);
    await dialog.defaultsButton.click();
    expect(dialog.shownLabels, ['Стан', 'Дата', 'Номер', 'Контрагент', 'Сума']);
    await dialog.applyButton.click();
    expect(table.shownNames, ['Стан', 'Дата', 'Номер', 'Контрагент', 'Сума']);
    // The measured width of the sum column again, not the user's.
    expect(table.widthOf('Сума'), isNot(closeTo(200, 1)));
    // The default is no choice at all: the keys are removed.
    expect(setup.lastSet(_prefKey), (sent: true, value: null));
    expect(setup.lastSet('cols.test.docs'), (sent: true, value: null));
  });

  testWidgets('«Типові налаштування» of the menu of the header at once', (
    tester,
  ) async {
    await _pump(
      tester,
      store: {
        'ui.pref.$_prefKey': '{"order": ["total", "date"], "hidden": ["date"]}',
      },
    );
    await _table(tester).openHeaderMenu('Сума');
    await _menu(tester).chooseExtra(DenseTableState.columnsDefaultsEntryId);
    expect(_table(tester).shownNames, [
      'Стан',
      'Дата',
      'Номер',
      'Контрагент',
      'Сума',
    ]);
  });

  testWidgets('a width dragged by the person is kept under the id of the '
      'columns', (tester) async {
    final setup = await _pump(tester);
    final table = _table(tester);
    final before = table.widthOf('Номер');
    await table.resizeHandle('Номер').dragBy(const Offset(40, 0));
    final stored = setup.lastSet('cols.test.docs');
    expect(stored.sent, isTrue);
    expect((stored.value! as Map)['number'], greaterThan(before));
  });

  testWidgets('an empty table: Shift+F10 opens the menu of the header', (
    tester,
  ) async {
    await _pump(tester, rows: const []);
    await _table(tester).openMenuByKeys();
    expect(_menu(tester).extraIds.first, DenseTableState.columnsEntryId);
    await _menu(tester).chooseExtraByKeys(DenseTableState.columnsEntryId);
    expect(_dialog(tester).exists, isTrue);
  });

  test('ColumnView keeps the order and puts a new column after its '
      'neighbour', () {
    final cols = [
      (key: 'a', label: 'A'),
      (key: 'b', label: 'B'),
      (key: 'c', label: 'C'),
      (key: 'd', label: 'D'),
    ];
    final view = ColumnView(
      order: const ['c', 'a', 'd', 'gone'],
      hidden: const {'d'},
    );
    expect(ColumnView.apply(cols, view: view, hiddenByDefault: {'b'}), [
      (key: 'c', label: 'C', shown: true),
      (key: 'a', label: 'A', shown: true),
      (key: 'b', label: 'B', shown: false),
      (key: 'd', label: 'D', shown: false),
    ]);
    expect(ColumnView.fromJson(view.toJson())!.toJson(), view.toJson());
    expect(ColumnView.fromJson('nonsense'), isNull);
  });
}
