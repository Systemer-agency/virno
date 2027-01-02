// The «Таблиця / Картки» switch has its own place. Put into the right corner of
// the header over the last column, with that column's label moved away from it,
// it would take a third of the width of a narrow last column («Методів» of
// «Модулі й простори» shown as «Ме…» on 1280×700 and 1920×1080). So:
// * the columns share the width minus the space of the switch: a fixed column
//   keeps its width, the switch is to the right of the last column and covers
//   no header;
// * a table without the switch (a data panel) has the whole width;
// * a table wider than its space, scrolled to its end, shows its last column
//   whole, left of the switch;
// * no sum is cut for it: the columns of words give the place.
//
// Generic: made-up columns of a table that opens its rows, no type of the
// program. The program's font is loaded, because whether a label is cut depends
// on the widths of its letters.

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../support/app_fonts.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';

typedef _Space = ({String code, String label, String kind, int methods});

const _spaces = <_Space>[
  (code: 'tasting.*', label: 'Дегустації', kind: 'Модуль', methods: 12),
  (code: 'cellar.*', label: 'Погріб і витримка', kind: 'Модуль', methods: 7),
  (
    code: 'bottling.*',
    label:
        'Розлив, етикетки, склад тари, партії вина, акти списання бою і '
        'звіти комісії про відповідність партій зразкам дегустації, '
        'журнал температур погреба, графік витримки й відбору проб, '
        'повернення тари від покупців і розрахунок втрат на розливі',
    kind: 'Модуль',
    methods: 31,
  ),
];

/// A list shaped like «Модулі й простори», with a narrow numeric column last.
List<GridColumn<_Space>> _columns({int extra = 0}) => [
  GridColumn(
    id: 'code',
    role: ColumnRole.code,
    label: 'Код',
    value: (s) => s.code,
  ),
  GridColumn(id: 'label', label: 'Що в ньому', value: (s) => s.label, flex: 4),
  for (var i = 1; i <= extra; i++)
    GridColumn(
      id: 'mark$i',
      role: ColumnRole.code,
      label: 'Ознака $i',
      value: (s) => s.kind,
    ),
  GridColumn(
    id: 'kind',
    role: ColumnRole.code,
    label: 'Вид',
    value: (s) => s.kind,
  ),
  GridColumn(
    id: 'methods',
    role: ColumnRole.amount,
    label: 'Методів',
    value: (s) => '${s.methods}',
  ),
];

Future<DenseTableHarness> _pump(
  WidgetTester tester, {
  required Size window,
  bool opens = true,
  int extra = 0,
  Map<String, String> store = const {},
  List<String>? heard,
  List<GridColumn<_Space>>? columns,
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final rpc = FakeRpc()..onValue('ui.prefs.set', {'ok': true});
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore(store)),
      ],
      child: MaterialApp(
        theme: AppTheme.of(),
        builder: (context, child) => InputModeScope(child: child!),
        home: Scaffold(
          key: UniqueKey(),
          body: DenseTable<_Space>(
            key: const Key('grid'),
            rows: _spaces,
            rowKey: (s) => s.code,
            sortPrefsId: 'spaces.test',
            onActivate: opens ? (_, _) {} : null,
            onContextMenu: (_, s, _, _) => heard?.add('меню ${s.code}'),
            columns: columns ?? _columns(extra: extra),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).byKey(DenseTableHarness.kind, const Key('grid'));
}

/// The counts of «Методів» the table does not show whole: a measured column
/// is as wide as its widest value.
List<String> _cutCounts(DenseTableHarness table) => [
  for (final c in table.clippedTexts())
    if (RegExp(r'^\d+$').hasMatch(c.text)) c.text,
];

void main() {
  setUpAll(loadAppFonts);

  for (final window in const [Size(1280, 700), Size(1920, 1080)]) {
    final name = '${window.width.toInt()}×${window.height.toInt()}';

    testWidgets('$name: the narrow last column keeps its width and its '
        'header; the switch stands right of it, in a place of its own', (
      tester,
    ) async {
      final table = await _pump(tester, window: window);
      expect(table.showsCards, isFalse);
      final toggle = table.layoutToggle;
      expect(toggle, isShown);
      final last = table.headerCellRect('Методів');
      // The column is measured from its label and values, so no count is cut.
      expect(_cutCounts(table), isEmpty);
      expect(table.headerLabel('Методів').isCut, isFalse);
      final button = toggle.button.rect;
      // Right of the last column, in the header, at the right edge.
      expect(button.left, greaterThanOrEqualTo(last.right - 0.5));
      expect(button.top, greaterThanOrEqualTo(last.top - 0.5));
      expect(
        button.bottom,
        lessThanOrEqualTo(last.top + DsSize.gridHeader + 0.5),
      );
      expect(button.right, closeTo(table.rect.right, 0.5));
      for (final c in ['Код', 'Що в ньому', 'Вид']) {
        expect(table.headerLabel(c).isCut, isFalse, reason: c);
      }
    });

    testWidgets('$name: the columns are those of a table without the '
        'switch; only the stretching one gives the place of the switch', (
      tester,
    ) async {
      final panel = await _pump(tester, window: window, opens: false);
      expect(panel.count(GridLayoutToggleHarness.kind), 0);
      final plain = {
        for (final c in ['Код', 'Що в ньому', 'Вид', 'Методів'])
          c: panel.headerCellRect(c).width,
      };
      // Without the switch the columns take the whole width.
      expect(
        plain.values.fold<double>(0, (a, b) => a + b),
        closeTo(panel.rect.width, 0.5),
      );

      final list = await _pump(tester, window: window);
      for (final c in ['Код', 'Вид', 'Методів']) {
        expect(list.headerCellRect(c).width, plain[c], reason: c);
      }
      expect(
        list.headerCellRect('Що в ньому').width,
        closeTo(plain['Що в ньому']! - DenseTableState.layoutGutter, 0.5),
      );
      expect(DenseTableState.layoutGutter, DsSize.control);
    });
  }

  testWidgets('the place of the switch is not taken from the sums: in every '
      'width where the columns fit without it the sums stay whole', (
    tester,
  ) async {
    for (var width = 820.0; width <= 1100; width += 20) {
      final table = await _pump(
        tester,
        window: Size(width, 700),
        columns: [
          // A column of words that is no wider than its label: it has no place
          // to give.
          GridColumn(
            id: 'label',
            role: ColumnRole.name,
            label: 'Контрагент або працівник',
            value: (_) => 'ТОВ',
          ),
          for (final (i, sum) in const [
            '1 234 567,00',
            '98 765 432,10',
            '12 300,00',
            '5 000 000,00',
            '14 500 000,00',
            '765 432,10',
            '2 400 000,00',
          ].indexed)
            GridColumn(
              id: 'sum$i',
              role: ColumnRole.amount,
              label: 'Сума $i',
              value: (_) => sum,
            ),
        ],
      );
      expect(table.layoutToggle, isShown, reason: '$width');
      expect(
        [
          for (final c in table.clippedTexts())
            if (c.text.endsWith(',00') || c.text.endsWith(',10')) c.text,
        ],
        isEmpty,
        reason: '$width',
      );
    }
  });

  testWidgets('1280×700: the first long press of a finger on a cut text of '
      'a cell opens the menu of the row, the tooltip does not take it', (
    tester,
  ) async {
    final heard = <String>[];
    final table = await _pump(
      tester,
      window: const Size(1280, 700),
      heard: heard,
    );
    expect(table.row(2).cell('Що в ньому').tooltip, isNotNull);
    await table.row(2).cell('Що в ньому').touchAndHold();
    expect(heard, ['меню bottling.*']);
  });

  group('layoutColumnsWithGutter', () {
    double sum(List<double> w) => w.fold<double>(0, (a, b) => a + b);
    const cols = [
      (width: 150.0, flex: 0, minWidth: 150.0),
      (width: null, flex: 4, minWidth: 300.0),
      (width: 90.0, flex: 0, minWidth: 90.0),
    ];

    test('room enough: the fixed columns keep their widths, the stretching '
        'one takes the rest less the place of the switch', () {
      final w = layoutColumnsWithGutter(cols, 1000, 32);
      expect(w, [150, 1000 - 32 - 150 - 90, 90]);
    });

    test('the columns fit only without the place of the switch: the '
        'stretching one gives it below its least width, nothing scrolls', () {
      // The least widths: 540 ≤ 560, but 540 > 560 − 32.
      final w = layoutColumnsWithGutter(cols, 560, 32);
      expect(w[0], 150);
      expect(w[2], 90);
      expect(sum(w), closeTo(560 - 32, 1e-9));
    });

    group('with a column of names', () {
      const text = (width: null, flex: 1, minWidth: 100.0);
      const name = (width: null, flex: 3, minWidth: 200.0);

      test('the other columns of words give the place, the names stay '
          'whole', () {
        final w = layoutColumnsWithGutter(
          const [name, text, text],
          400,
          32,
          names: const {0},
        );
        expect(w, [200, 100 - 16, 100 - 16]);
      });

      test('they give a quarter of their widths at most, the names the '
          'rest', () {
        final w = layoutColumnsWithGutter(
          const [name, text],
          300,
          32,
          names: const {0},
        );
        expect(w, [200 - 7, 100 - 25]);
      });

      test('a column of words is not cut under its label: the names give '
          'the rest', () {
        final w = layoutColumnsWithGutter(
          const [name, text],
          300,
          32,
          names: const {0},
          labels: const {1: 90},
        );
        expect(w, [200 - 22, 90]);
      });

      test('when the stretching columns cannot give without cutting their '
          'labels, the widest other column does', () {
        const code = (width: 150.0, flex: 0, minWidth: 150.0);
        final w = layoutColumnsWithGutter(
          const [code, text],
          250,
          32,
          labels: const {0: 60, 1: 100},
        );
        expect(w, [150 - 32, 100]);
      });

      test('no other column of words: the names give the place', () {
        final w = layoutColumnsWithGutter(const [name], 200, 32, names: {0});
        expect(w, [200 - 32]);
      });
    });

    test('too wide either way: the least widths, the table scrolls', () {
      final w = layoutColumnsWithGutter(cols, 400, 32);
      expect(w, [150, 300, 90]);
    });

    test('only fixed columns that fit without the place: the widest gives '
        'it', () {
      const fixed = [
        (width: 100.0, flex: 0, minWidth: 100.0),
        (width: 300.0, flex: 0, minWidth: 300.0),
        (width: 90.0, flex: 0, minWidth: 90.0),
      ];
      final w = layoutColumnsWithGutter(fixed, 500, 32);
      expect(w, [100, 300 - 22, 90]);
    });

    test('no place of the switch: as layoutColumns', () {
      expect(layoutColumnsWithGutter(cols, 1000, 0), layoutColumns(cols, 1000));
    });
  });

  // Measured columns that are empty in every row give up their room first, down
  // to their labels on two lines and in proportion to what each can give,
  // before a column of words is cut or the table scrolls.
  group('giveEmptyRoom', () {
    const cols = [
      (width: null, flex: 3, minWidth: 200.0), // «Працівник»
      (width: 120.0, flex: 0, minWidth: 120.0), // «Сума», filled
      (width: 130.0, flex: 0, minWidth: 130.0), // a date, empty
      (width: 150.0, flex: 0, minWidth: 150.0), // an amount, empty
    ];
    const floors = <double?>[null, null, 30, 50];

    test('the columns fit: nothing changes', () {
      expect(giveEmptyRoom(cols, floors, 600), cols);
    });

    test('too wide: the empty ones narrow by what is missing, the filled '
        'ones and the words keep theirs', () {
      // 600 needed, 500 given: the empty columns give up 100 of the 200 they
      // can.
      final w = giveEmptyRoom(cols, floors, 500);
      expect(w[0], cols[0]);
      expect(w[1], cols[1]);
      expect(w[2].width, closeTo(130 - 100 * 0.5, 1e-9));
      expect(w[3].width, closeTo(150 - 100 * 0.5, 1e-9));
      expect(w[2].minWidth, w[2].width);
    });

    test('too wide even then: the empty ones stand at their labels, the '
        'table scrolls', () {
      final w = giveEmptyRoom(cols, floors, 300);
      expect([for (final c in w) c.width ?? c.minWidth], [200, 120, 30, 50]);
    });

    test('a stretching measured column (a table of values alone) gives its '
        'least width', () {
      const values = [
        (width: null, flex: 1, minWidth: 120.0),
        (width: null, flex: 1, minWidth: 140.0),
      ];
      final w = giveEmptyRoom(values, const [null, 40], 200);
      expect(w[0], values[0]);
      expect(w[1], (width: null, flex: 1, minWidth: 80.0));
    });
  });

  testWidgets('a phone, the table chosen: a table wider than the window '
      'scrolled to its end shows the last column whole, left of the switch', (
    tester,
  ) async {
    final table = await _pump(
      tester,
      window: WindowSize.phone,
      extra: 3,
      store: {GridLayoutChoice.storeKey('spaces.test'): 'table'},
    );
    expect(table.showsCards, isFalse);
    expect(table.scrollsHorizontally, isTrue);
    await table.scrollHorizontallyTo(double.infinity);
    final last = table.headerCellRect('Методів');
    final button = table.layoutToggle.button.rect;
    expect(_cutCounts(table), isEmpty);
    expect(table.headerLabel('Методів').isCut, isFalse);
    expect(button.left, greaterThanOrEqualTo(last.right - 0.5));
    expect(button.right, closeTo(table.rect.right, 0.5));
    // Under the switch the sheet has a margin down to its bottom edge: the rows
    // are cut at its line, not in the middle of the sheet.
    final margin = table.marginRect!;
    expect(margin.left, closeTo(button.left, 0.5));
    expect(margin.right, closeTo(table.rect.right, 0.5));
    expect(margin.bottom, closeTo(table.rect.bottom, 0.5));
  });

  testWidgets('a table that fits has no margin: its rows go to the edge', (
    tester,
  ) async {
    final table = await _pump(tester, window: const Size(1280, 700));
    expect(table.scrollsHorizontally, isFalse);
    expect(table.marginRect, isNull);
  });
}
