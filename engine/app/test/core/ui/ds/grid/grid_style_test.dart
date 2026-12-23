// The grid engines — DenseTable, ReportTable, TableSectionGrid (and the
// MatrixGrid for the lines of a theme) — look the same («Таблиці»): header
// height, colour and text, row height, stripes, the selection colour and the
// totals footer all come from GridStyle / DsGrid. The test renders each engine
// with two rows and measures what the user sees.
//
// The lines a theme paints (`DsShape`: stripes, vertical rules, lined rows, the
// selection bar, the rule above the totals) take no room: each of the four
// engines is laid out with every flag off, with each one on and with all of
// them on, and the rectangles of its cells and texts stay the same.
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/matrix_grid/matrix_grid.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';

/// The theme the engines are compared in: every variant of the client.
var _variant = AppThemeVariant.chekchek;

ColorScheme get _scheme => AppTheme.of(_variant).colorScheme;

Future<void> _pumpAlone(
  WidgetTester tester,
  Widget child, {
  ThemeData? theme,
}) async {
  tester.view.physicalSize = const Size(1000, 600);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: theme ?? AppTheme.of(_variant),
      home: Scaffold(body: child),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _pumpDenseTable(WidgetTester tester, {ThemeData? theme}) =>
    _pumpAlone(
      tester,
      theme: theme,
      DenseTable<(String, String)>(
        key: const Key('grid'),
        autofocus: true,
        rows: const [('Перший', '1,00'), ('Другий', '2,00')],
        footer: const GridFooter(children: [Text('Разом: 3,00')]),
        columns: [
          GridColumn(id: 'name', label: 'Назва', value: (r) => r.$1),
          GridColumn(
            id: 'sum',
            role: ColumnRole.amount,
            label: 'Сума',
            value: (r) => r.$2,
          ),
        ],
      ),
    );

Future<GridLook> _denseTable(WidgetTester tester) async {
  await _pumpDenseTable(tester);
  return _grid(tester)
      .look(header: 'Назва', row0: 'Перший', row1: 'Другий', scheme: _scheme);
}

ReportResult _report() => ReportResult.fromJson({
  'columns': [
    {'key': 'name', 'label': 'Назва', 'type': 'string'},
    {'key': 'sum', 'label': 'Сума', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'name': 'Перший', 'sum': '1.00'},
    },
    {
      'cells': {'name': 'Другий', 'sum': '2.00'},
    },
  ],
  'totals': {'sum': '3.00'},
});

Future<GridLook> _reportTable(WidgetTester tester) async {
  await _pumpAlone(
    tester,
    ReportTable(
      key: const Key('grid'),
      result: _report(),
      collapsed: const {},
      onToggle: (_) {},
      onDrill: (_) {},
    ),
  );
  return _grid(tester)
      .look(header: 'Назва', row0: 'Перший', row1: 'Другий', scheme: _scheme);
}

/// The sales invoice of the fixtures with a second line of goods.
JsonMap _twoLineInvoice() {
  final doc = invoiceJson();
  final goods = [
    for (final r in asJsonList(asJsonMap(doc['tables'])['goods'])) asJsonMap(r),
  ];
  doc['tables'] = {
    'goods': [
      ...goods,
      {...goods.single, 'qty': '3.000'},
    ],
    'services': <JsonMap>[],
  };
  return recalcInvoice(doc);
}

Future<GridLookHarness> _pumpSectionGrid(
  WidgetTester tester, {
  List<Override> overrides = const [],
}) async {
  final rpc = standardRpc()..onValue('doc.get', _twoLineInvoice());
  final app = await pumpApp(
    tester,
    rpc,
    location: '/documents/$invoiceId',
    store: {'session.period': '2026-03', 'ui.theme': _variant.name},
    overrides: overrides,
  );
  final goods = app.documentForm.table('goods');
  // A click on the first line gives the grid the focus.
  expect(goods.cell(0, 'Кількість').text, '2,000');
  await goods.cell(0, 'Кількість').tap();
  return app.screen.first(GridLookHarness.kind);
}

Future<GridLook> _sectionGrid(WidgetTester tester) async =>
    (await _pumpSectionGrid(tester))
        .look(header: '№', row0: '1', row1: '2', scheme: _scheme);

/// A report with a group of columns over two of them, a long label that
/// spills over the empty cells right of it and totals.
ReportResult _groupedReport() => ReportResult.fromJson({
  'columns': [
    {'key': 'name', 'label': 'Назва', 'type': 'string'},
    {'key': 'note', 'label': 'Примітка', 'type': 'string'},
    {'key': 'dt', 'label': 'Дт', 'type': 'amount', 'group': 'Обороти'},
    {'key': 'ct', 'label': 'Кт', 'type': 'amount', 'group': 'Обороти'},
    {'key': 'sum', 'label': 'Сума', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'name': 'Перший', 'note': 'Примітка', 'dt': '1.00'},
    },
    {
      'cells': {'name': 'Другий', 'note': 'Сальдо на початок періоду'},
    },
    {
      'cells': {'name': 'Третій', 'ct': '2.00', 'sum': '3.00'},
    },
  ],
  'totals': {'dt': '1.00', 'ct': '2.00', 'sum': '3.00'},
});

/// Deliveries: counterparties × days of February, a cell — the quantity.
final _deliveries = TableMeta.fromJson({
  'name': 'deliveries',
  'label': 'Поставки',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
    {'name': 'day', 'label': 'День', 'kind': 'DATE'},
    {'name': 'qty', 'label': 'Кількість', 'kind': 'DECIMAL'},
  ],
  'shape': {
    'kind': 'MATRIX',
    'rowsBy': 'counterparty',
    'colsBy': 'day',
    'value': 'qty',
    'colsFrom': 'month',
    // The server gives the quantity of a day for the footer line (the grid adds
    // nothing up).
    'colAttributes': [
      {'name': 'dayQty', 'label': 'Разом', 'kind': 'DECIMAL'},
    ],
  },
});

/// The five engines, each drawn in a theme, with a selected row in a
/// focused grid (except a report, which has a current cell) and a totals
/// footer (except a document table, which has none).
typedef _Engine = ({
  String name,
  bool footer,
  bool selection,
  Future<GridLookHarness> Function(WidgetTester, ThemeData) open,
});

final _engines = <_Engine>[
  (
    name: 'DenseTable',
    footer: true,
    selection: true,
    open: (tester, theme) async {
      await _pumpDenseTable(tester, theme: theme);
      return _grid(tester);
    },
  ),
  (
    name: 'ReportTable',
    footer: true,
    selection: false,
    open: (tester, theme) async {
      await _pumpAlone(
        tester,
        theme: theme,
        ReportTable(
          key: const Key('grid'),
          result: _groupedReport(),
          collapsed: const {},
          onToggle: (_) {},
          onDrill: (_) {},
        ),
      );
      return _grid(tester);
    },
  ),
  (
    name: 'TableSectionGrid',
    footer: false,
    selection: true,
    open: (tester, theme) => _pumpSectionGrid(
      tester,
      overrides: [appThemeProvider.overrideWithValue(theme)],
    ),
  ),
  (
    name: 'MatrixGrid',
    footer: true,
    selection: true,
    open: (tester, theme) async {
      await pumpHost(
        tester,
        Theme(
          data: theme,
          child: MatrixGrid(
            table: _deliveries,
            rows: const [
              {
                'counterparty': 'cp-a',
                r'counterparty$': 'ТОВ «Акорд»',
                'day': '2026-02-02',
                'qty': '5.000',
              },
              {
                'counterparty': 'cp-b',
                r'counterparty$': 'ТОВ «Берег»',
                'day': '2026-02-10',
                'qty': '1',
              },
            ],
            values: const {'month': '2026-02'},
            info: const MatrixInfo(
              colInfo: [
                {'day': '2026-02-02', 'dayQty': '5'},
                {'day': '2026-02-10', 'dayQty': '1'},
              ],
            ),
            autofocus: true,
            onChanged: (_) {},
          ),
        ),
      );
      return ScreenHarness(tester).first(GridLookHarness.kind);
    },
  ),
];

/// [shape] with all grid lines turned off.
DsShape _plain(DsShape shape) => shape.copyWith(
  gridStripes: false,
  gridColumnRules: false,
  gridRowRules: false,
  gridFooterRule: GridFooterRule.single,
  gridSelectionBar: false,
);

/// Every way a theme may paint a grid, by name: each flag of `DsShape` on
/// alone, then all of them.
final _shapes = <String, DsShape Function(DsShape)>{
  'смуги': (s) => _plain(s).copyWith(gridStripes: true),
  'графи': (s) => _plain(s).copyWith(gridColumnRules: true),
  'лінійовані рядки': (s) => _plain(s).copyWith(gridRowRules: true),
  'смуга вибраного рядка': (s) => _plain(s).copyWith(gridSelectionBar: true),
  'товста риска над підвалом': (s) =>
      _plain(s).copyWith(gridFooterRule: GridFooterRule.thick),
  'подвійна риска над підвалом': (s) =>
      _plain(s).copyWith(gridFooterRule: GridFooterRule.doubled),
  'усе разом': (s) => s.copyWith(
    gridStripes: true,
    gridColumnRules: true,
    gridRowRules: true,
    gridFooterRule: GridFooterRule.doubled,
    gridSelectionBar: true,
  ),
};

/// The theme of [variant] with its shape changed by [shape].
ThemeData _themeWith(AppThemeVariant variant, DsShape Function(DsShape) shape) {
  final t = variant.spec;
  return AppTheme.build(
    DsThemeSpec(
      code: t.code,
      label: t.label,
      description: t.description,
      scheme: t.scheme,
      tones: t.tones,
      colors: t.colors,
      shape: shape(t.shape),
    ),
  );
}

/// The grid of a gallery (key `grid`).
GridLookHarness _grid(WidgetTester tester) =>
    ScreenHarness(tester).byKey(GridLookHarness.kind, const Key('grid'));

void main() {
  for (final variant in AppThemeVariant.values) {
    // The odd row is striped only in a theme with stripes («Каламар» draws
    // lines between its rows instead); the rest is the same in every theme.
    final expected = (
      headerHeight: DsGrid.headerHeight,
      rowHeight: DsGrid.rowHeight,
      headerFontSize: DsFontSize.caption,
      headerWeight: FontWeight.w600,
      headerColoured: true,
      firstRowSelected: true,
      secondRowStriped: variant.spec.shape.gridStripes,
    );
    group('тема «${variant.label}»', () {
      setUp(() => _variant = variant);
      tearDown(() => _variant = AppThemeVariant.chekchek);

      testWidgets('DenseTable has the grid look', (tester) async {
        expect(await _denseTable(tester), expected);
        expect(
          ScreenHarness(tester).first(GridFooterHarness.kind).size.height,
          DsGrid.footerHeight,
        );
      });

      testWidgets('ReportTable has the grid look', (tester) async {
        expect(await _reportTable(tester), expected);
        expect(
          ScreenHarness(tester)
              .first(ReportTableHarness.kind)
              .totals
              .size
              .height,
          DsGrid.footerHeight,
        );
      });

      testWidgets('TableSectionGrid has the grid look', (tester) async {
        expect(await _sectionGrid(tester), expected);
      });

      for (final engine in _engines) {
        testWidgets('${engine.name}: the lines of a theme take no room', (
          tester,
        ) async {
          final plain = await engine.open(tester, _themeWith(variant, _plain));
          final cells = plain.layout;
          expect(cells.length, greaterThan(5));
          final none = plain.lines;
          expect(
            [none.columnRules, none.rowRules, none.selectionBars],
            [0, 0, 0],
          );
          expect(none.footerRules, isEmpty);
          for (final MapEntry(key: name, value: shape) in _shapes.entries) {
            final grid = await engine.open(tester, _themeWith(variant, shape));
            expect(grid.layout, cells, reason: '${engine.name}: $name');
            final lines = grid.lines;
            final all = name == 'усе разом';
            final s = shape(variant.spec.shape);
            // Each flag paints what it says, and only that.
            expect(
              lines.columnRules > 0,
              s.gridColumnRules,
              reason: '${engine.name}: $name — графи',
            );
            expect(
              lines.rowRules > 0,
              s.gridRowRules,
              reason: '${engine.name}: $name — лінійовані рядки',
            );
            expect(
              lines.selectionBars,
              s.gridSelectionBar && engine.selection ? 1 : 0,
              reason: '${engine.name}: $name — смуга вибраного рядка',
            );
            expect(
              lines.footerRules,
              engine.footer && s.gridFooterRule != GridFooterRule.single
                  ? {s.gridFooterRule}
                  : <GridFooterRule>{},
              reason: '${engine.name}: $name — риска над підвалом',
            );
            if (all) expect(lines.columnRules, greaterThan(2));
          }
        });
      }
    });
  }

  group('GridPaint', () {
    const size = Size(100, 28);
    const rule = Color(0xFF00FF00);
    const ink = Color(0xFF0000FF);

    test('paints rules, the line under a row and the bar where it says, '
        'inside the part', () {
      const paint = GridPaint(
        rules: [40, 70, 100, -1],
        ruleColor: rule,
        underline: rule,
        bar: ink,
      );
      expect(paint.strokes(size), [
        (const Rect.fromLTWH(40, 0, 1, 28), rule),
        (const Rect.fromLTWH(70, 0, 1, 28), rule),
        (const Rect.fromLTWH(0, 27, 100, 1), rule),
        (const Rect.fromLTWH(0, 0, DsGrid.selectionBarWidth, 28), ink),
      ]);
      expect(paint.padding, EdgeInsets.zero);
    });

    test('the rule above a footer: none, thick or doubled', () {
      List<(Rect, Color)> over(GridFooterRule r) =>
          GridPaint(overline: r, overlineColor: ink).strokes(size);
      expect(over(GridFooterRule.single), isEmpty);
      expect(over(GridFooterRule.thick), [
        (const Rect.fromLTWH(0, 0, 100, DsGrid.footerRuleThick), ink),
      ]);
      expect(over(GridFooterRule.doubled), [
        (const Rect.fromLTWH(0, 0, 100, 1), ink),
        (const Rect.fromLTWH(0, 3, 100, 1), ink),
      ]);
    });

    test('GridStyle paints a line only when the theme says so', () {
      final scheme = AppTheme.of(AppThemeVariant.chekchek).colorScheme;
      final off = GridStyle(
        scheme,
        DsColors.chekchek,
        _plain(DsShape.chekchek),
      );
      final on = GridStyle(
        scheme,
        DsColors.chekchek,
        DsShape.chekchek.copyWith(
          gridColumnRules: true,
          gridRowRules: true,
          gridFooterRule: GridFooterRule.thick,
          gridSelectionBar: true,
        ),
      );
      List<(Rect, Color)> strokes(Decoration d) =>
          (d as GridPaint).strokes(size);
      expect(strokes(off.rowBackground(columns: const [40])), isEmpty);
      expect(strokes(off.rowForeground(selected: true)), isEmpty);
      expect(strokes(off.headerForeground(columns: const [40])), isEmpty);
      expect(strokes(off.cellForeground()), isEmpty);
      expect(strokes(off.footerForeground(columns: const [40])), isEmpty);
      expect(strokes(on.rowBackground(columns: const [40])), hasLength(2));
      expect(strokes(on.rowForeground(selected: true)), hasLength(1));
      expect(
        strokes(on.rowForeground(selected: true, focused: false)),
        isEmpty,
      );
      expect(strokes(on.rowForeground()), isEmpty);
      expect(strokes(on.cellForeground()), [
        (const Rect.fromLTWH(0, 0, 1, 28), scheme.outlineVariant),
      ]);
      expect(strokes(on.cellForeground(rule: false)), isEmpty);
      expect(strokes(on.footerForeground(columns: const [40])), hasLength(2));
      // The fill of a row is kept under the rules.
      expect(
        (on.rowBackground(color: scheme.gridStripe) as GridPaint).fill,
        scheme.gridStripe,
      );
    });

    test('the edges between columns', () {
      expect(GridStyle.columnEdges(const [10, 20, 30]), [10, 30]);
      expect(GridStyle.columnEdges(const [10]), isEmpty);
      expect(GridStyle.columnEdges(const []), isEmpty);
    });
  });

  testWidgets('a report header grows to two lines only for a long label', (
    tester,
  ) async {
    await _pumpAlone(
      tester,
      SizedBox(
        width: 260,
        child: ReportTable(
          key: const Key('grid'),
          result: ReportResult.fromJson({
            'columns': [
              {'key': 'name', 'label': 'Назва', 'type': 'string'},
              {
                'key': 'sum',
                'label': 'Сальдо на кінець періоду за дебетом',
                'type': 'amount',
              },
            ],
            'rows': [
              {
                'cells': {'name': 'Перший', 'sum': '1.00'},
              },
            ],
          }),
          collapsed: const {},
          onToggle: (_) {},
          onDrill: (_) {},
        ),
      ),
    );
    final grid = _grid(tester);
    final top = grid.rect.top;
    final row = grid.textOf('Перший').rect.center.dy;
    expect(
      row - DsGrid.rowHeight / 2 - top,
      GridStyle.headerHeightOf(grid.element, 2),
    );
  });
}
