// A report wider than its space keeps its key amounts in view; otherwise at 820
// px «Сальдо на кінець, Кт» of the trial balance is behind the right edge. If
// the last group of the header (or the last column) is numeric, it stays at the
// right edge, as the first column stays at the left. This follows from the
// column types, with no code of any report.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_logic.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';
import 'report_table_harness.dart';

/// [groups]: a two-tier header; [labelled]: one tier with the group in the labels («Сальдо на кінець, Дт»), as in the server's trial balance.
ReportResult _sheet({bool groups = true, bool labelled = false}) =>
    ReportResult.fromJson({
      'title': 'Відомість тестового модуля',
      'columns': [
        {'key': 'account', 'label': 'Рахунок', 'type': 'string'},
        {'key': 'name', 'label': 'Назва', 'type': 'string'},
        for (final (k, g) in [
          ('openDr', 'Сальдо на початок'),
          ('openCr', 'Сальдо на початок'),
          ('turnDr', 'Обороти'),
          ('turnCr', 'Обороти'),
          ('closeDr', 'Сальдо на кінець'),
          ('closeCr', 'Сальдо на кінець'),
        ])
          {
            'key': k,
            'label': labelled
                ? '$g, ${k.endsWith('Dr') ? 'Дт' : 'Кт'}'
                : (k.endsWith('Dr') ? 'Дт' : 'Кт'),
            'type': 'amount',
            if (groups) 'group': g,
          },
      ],
      'rows': [
        {
          'cells': {
            'account': '631',
            'name': 'Розрахунки з вітчизняними постачальниками',
            'openDr': '0.00',
            'openCr': '1000.00',
            'turnDr': '200.00',
            'turnCr': '300.00',
            'closeDr': '0.00',
            'closeCr': '1100.00',
          },
        },
      ],
    });

void main() {
  testWidgets('a narrow table keeps the last group at the right edge', (
    tester,
  ) async {
    final table = await pumpReportTable(tester, _sheet(), width: 620);
    expect(table.scrollsHorizontally, isTrue);
    expect(table.keyCellsCount, greaterThan(0));
    expect(
      table.rightEdgeOf(0, 'closeCr'),
      lessThanOrEqualTo(table.visibleWidth + 0.5),
    );
    await table.scrollBy(const Offset(-200, 0));
    expect(
      table.rightEdgeOf(0, 'closeCr'),
      lessThanOrEqualTo(table.visibleWidth + 0.5),
    );
    expect(
      table.cell(0, 'closeCr').text.replaceAll(RegExp(r'\s'), ''),
      '1100,00',
    );
  });

  testWidgets('without groups the last numeric column stays', (tester) async {
    final table = await pumpReportTable(
      tester,
      _sheet(groups: false),
      width: 620,
    );
    expect(table.keyCellsCount, greaterThan(0));
    expect(
      table.rightEdgeOf(0, 'closeCr'),
      lessThanOrEqualTo(table.visibleWidth + 0.5),
    );
  });

  // вада 0.18.0, п. 1: a tablet in portrait kept «Сальдо на кінець, Кт»
  // alone, laid over «Сальдо на кінець, Дт» that scrolled under it
  testWidgets('one tier with the group in the labels keeps the pair', (
    tester,
  ) async {
    final table = await pumpReportTable(
      tester,
      _sheet(groups: false, labelled: true),
      // The test font is wider than the app's: 900 px here is the place of the
      // trial balance on a tablet in portrait.
      width: 900,
    );
    expect(table.scrollsHorizontally, isTrue);
    expect(table.isKeyCell(0, 'closeCr'), isTrue);
    expect(table.isKeyCell(0, 'closeDr'), isTrue);
    expect(table.isKeyCell(0, 'turnCr'), isFalse);
    // Side by side, both whole in view.
    expect(
      table.rightEdgeOf(0, 'closeDr'),
      lessThanOrEqualTo(table.leftEdgeOf(0, 'closeCr') + 0.5),
    );
    expect(
      table.rightEdgeOf(0, 'closeCr'),
      lessThanOrEqualTo(table.visibleWidth + 0.5),
    );
    expect(table.cell(0, 'closeDr').text.replaceAll(RegExp(r'\s'), ''), '0,00');
  });

  // The label rule pins a pair of columns, not more and not a text column;
  // other reports are not affected.
  test('keyColumnsOf: only a run of amounts with one group in the labels', () {
    ReportColumn col(String label, [String type = 'amount']) =>
        ReportColumn.fromJson({'key': label, 'label': label, 'type': type});
    // The trial balance of the server: the pair of the closing balance.
    expect(
      keyColumnsOf([
        col('Рахунок', 'string'),
        col('Обороти, Дт'),
        col('Обороти, Кт'),
        col('Сальдо на кінець, Дт'),
        col('Сальдо на кінець, Кт'),
      ], const []),
      2,
    );
    // A register: the columns before the last are in other groups, so only the
    // last one is pinned.
    expect(
      keyColumnsOf([
        col('Документ', 'string'),
        col('Сума без ПДВ, грн'),
        col('ПДВ, грн'),
        col('Сума, грн'),
      ], const []),
      1,
    );
    // A text column with the same group ends the run.
    expect(
      keyColumnsOf([
        col('Рахунок', 'string'),
        col('Залишок, примітка', 'string'),
        col('Залишок, Дт'),
        col('Залишок, Кт'),
      ], const []),
      2,
    );
    // never the first column
    expect(keyColumnsOf([col('Сума, Дт'), col('Сума, Кт')], const []), 1);
  });

  test('labelGroupOf: the text before the last comma', () {
    expect(labelGroupOf('Сальдо на кінець, Кт'), 'Сальдо на кінець');
    expect(labelGroupOf('Обороти, Дт'), 'Обороти');
    expect(labelGroupOf('Сума'), isNull);
    expect(labelGroupOf(', Кт'), isNull);
  });

  // Only whole columns stand between the first column and the key ones;
  // otherwise the pinned balance would cover part of the column next to it,
  // showing «Відкла…» for «Відкладено» with its numbers hidden («Залишки
  // відпусток» at 1300 px). Scrolling brings in the others, whole at the end
  // too.
  for (final width in [540.0, 620.0, 660.0, 700.0, 780.0]) {
    testWidgets('$width px: the key columns lie over no part of a column', (
      tester,
    ) async {
      final table = await pumpReportTable(tester, _sheet(), width: width);
      expect(table.scrollsHorizontally, isTrue);
      const middle = ['name', 'openDr', 'openCr', 'turnDr', 'turnCr'];
      void whole(String at) {
        final edge = table.leftEdgeOf(0, 'closeDr');
        for (final c in middle) {
          final left = table.leftEdgeOf(0, c);
          final right = table.rightEdgeOf(0, c);
          expect(
            right <= edge + 0.5 || left >= edge - 0.5,
            isTrue,
            reason: '$at: $c $left–$right, the key columns from $edge',
          );
        }
      }

      whole('the start');
      await table.scrollBy(const Offset(-2000, 0));
      // The end: the last column of the middle ends where the key ones begin.
      expect(
        table.rightEdgeOf(0, 'turnCr'),
        closeTo(table.leftEdgeOf(0, 'closeDr'), 0.5),
      );
    });
  }

  test('snapToKeyColumns: the room left of the key columns holds whole '
      'columns; the rest goes to the columns that stretch', () {
    const cols = [
      (width: null, flex: 4, minWidth: 160.0),
      (width: 100.0, flex: 0, minWidth: 100.0),
      (width: 100.0, flex: 0, minWidth: 100.0),
      (width: 100.0, flex: 0, minWidth: 100.0),
      (width: 120.0, flex: 0, minWidth: 120.0),
    ];
    const widths = [160.0, 100.0, 100.0, 100.0, 120.0];
    // 520 − 160 − 120 = 240: two whole columns, 40 for the first one
    expect(snapToKeyColumns(cols, widths, key: 1, place: 520), [
      200,
      100,
      100,
      100,
      120,
    ]);
    // The first one keeps its width on a phone: the shown ones take it.
    expect(
      snapToKeyColumns(cols, widths, key: 1, place: 520, firstKeeps: true),
      [160, 120, 120, 100, 120],
    );
    // Everything fits, no key column, no room for one: as they were.
    expect(snapToKeyColumns(cols, widths, key: 1, place: 580), widths);
    expect(snapToKeyColumns(cols, widths, key: 0, place: 520), widths);
    expect(snapToKeyColumns(cols, widths, key: 1, place: 330), widths);
  });

  // «Залишки відпусток»: a name and columns of amounts
  ReportResult leaves() => ReportResult.fromJson({
    'title': 'Залишки тестового модуля',
    'columns': [
      {'key': 'person', 'label': 'Працівник', 'type': 'string'},
      for (final (k, label) in [
        ('earned', 'Зароблено'),
        ('used', 'Використано'),
        ('kept', 'Відкладено'),
        ('left', 'Залишок'),
      ])
        {'key': k, 'label': label, 'type': 'amount'},
    ],
    'rows': [
      {
        'cells': {
          'person': 'Ткач Тарас Іванович',
          'earned': '24.00',
          'used': '10.00',
          'kept': '4.00',
          'left': '10.00',
        },
      },
    ],
  });

  testWidgets('a report a few dozen pixels wider than its place fits: the '
      'first text column gives of its share', (tester) async {
    const amounts = ['earned', 'used', 'kept', 'left'];
    double sum(ReportTableHarness t) =>
        [for (final c in amounts) t.cell(0, c).rect.width]
            .fold<double>(0, (a, b) => a + b);
    final wide = await pumpReportTable(tester, leaves(), width: 1400);
    final values = sum(wide);
    final table = await pumpReportTable(
      tester,
      leaves(),
      width: values + ReportTable.squeezedFirstWidth + 20,
    );
    expect(table.scrollsHorizontally, isFalse);
    expect(sum(table), closeTo(values, 0.5));
    expect(
      table.cell(0, 'person').rect.width,
      closeTo(ReportTable.squeezedFirstWidth + 20, 0.5),
    );
  });

  testWidgets('a table that fits has no key cells of their own', (
    tester,
  ) async {
    final table = await pumpReportTable(tester, _sheet(), width: 1400);
    expect(table.scrollsHorizontally, isFalse);
    expect(table.keyCellsCount, 0);
  });
}
