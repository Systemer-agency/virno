import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_logic.dart';
import 'package:oblik/features/reports/report_viewer_page/report_print.dart';

import '../../harness_core/harness.dart';

/// Журнал 1 (наказ № 356, п. 19–20) in miniature: the row label, then
/// three credit columns of 30 under one group header, then «Разом».
ReportResult journalResult({int extraColumns = 0}) => ReportResult.fromJson({
  'title': 'Журнал 1',
  'subtitle': 'за березень 2025 р.',
  'columns': [
    {'key': 'row', 'label': 'Дата', 'type': 'string'},
    for (final c in ['311', '361', '631'])
      {
        'key': 'cr30_$c',
        'label': c,
        'type': 'amount',
        'group': 'З кредиту рахунку 30 в дебет рахунків',
        'hint': 'Рахунок $c',
      },
    for (var i = 0; i < extraColumns; i++)
      {
        'key': 'x$i',
        'label': 'Дт ${640 + i}',
        'type': 'amount',
        'group': 'З кредиту рахунку 31 в дебет рахунків',
      },
    {'key': 'total', 'label': 'Разом', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {
        'row': '03.03.2025',
        'cr30_311': '10000.00',
        'cr30_631': '1800.00',
        'total': '11800.00',
      },
    },
  ],
  'totals': {
    'cr30_311': '10000.00',
    'cr30_631': '1800.00',
    'total': '11800.00',
  },
});

void main() {
  group('model', () {
    test('a column without group and hint parses to null', () {
      final c = ReportColumn.fromJson({'key': 'a', 'label': 'A'});
      expect(c.group, isNull);
      expect(c.hint, isNull);
      final empty = ReportColumn.fromJson({
        'key': 'a',
        'group': '',
        'hint': '',
      });
      expect(empty.group, isNull);
      expect(empty.hint, isNull);
    });

    test('group and hint are read from the server column', () {
      final c = ReportColumn.fromJson({
        'key': 'dr_30',
        'label': '30',
        'type': 'amount',
        'group': 'Обороти за дебетом',
        'hint': 'З кредиту рахунку 30 «Готівка» за Журналом № 1',
      });
      expect(c.group, 'Обороти за дебетом');
      expect(c.hint, 'З кредиту рахунку 30 «Готівка» за Журналом № 1');
    });

    test('adjacent columns with the same group form one span', () {
      final spans = columnSpans(journalResult().columns);
      expect(spans, const [
        ColumnSpan(0, 1, null),
        ColumnSpan(1, 3, 'З кредиту рахунку 30 в дебет рахунків'),
        ColumnSpan(4, 1, null),
      ]);
      expect(columnSpans(const [ReportColumn(key: 'a', label: 'A')]), isEmpty);
    });

    test('CSV writes a grouped column as «група / мітка»', () {
      final csv = reportToCsv(journalResult());
      final header = csv.split('\r\n')[2];
      expect(
        header,
        'Дата;З кредиту рахунку 30 в дебет рахунків / 311;'
        'З кредиту рахунку 30 в дебет рахунків / 361;'
        'З кредиту рахунку 30 в дебет рахунків / 631;Разом',
      );
    });

    test('HTML print has a two-tier header with colspan and rowspan', () {
      final html = reportToHtml(
        PrintDocument(
          result: journalResult(),
          title: 'Журнал 1',
          generatedAt: DateTime(2025, 4, 1),
        ),
      );
      expect(html, contains('<th rowspan="2">Дата</th>'));
      expect(
        html,
        contains(
          '<th colspan="3" class="group">'
          'З кредиту рахунку 30 в дебет рахунків</th>',
        ),
      );
      expect(html, contains('title="Рахунок 311"'));
      expect(html, contains('<th class="num" rowspan="2">Разом</th>'));
    });
  });

  testWidgets(
    'three columns with one group: one group text over three labels',
    (tester) async {
      final table = await pumpReportTable(tester, journalResult());
      expect(table, showsText('З кредиту рахунку 30 в дебет рахунків'));
      final group = table.group(1);
      for (final label in ['311', '361', '631']) {
        expect(group, showsText(label));
      }
      // Columns without a group are outside of it and span both tiers.
      expect(group, hidesText('Дата'));
      final groupBox = group.rect;
      final date = table.header('row').rect;
      expect(date.top, groupBox.top);
      expect(date.height, closeTo(groupBox.height, 1));
      // The group header is above the labels.
      expect(table.groupTitle(1).text, 'З кредиту рахунку 30 в дебет рахунків');
      expect(
        table.groupTitle(1).rect.bottom,
        lessThanOrEqualTo(table.headerLabel('311').rect.top),
      );
    },
  );

  testWidgets('a group of one column lays out without overflow', (
    tester,
  ) async {
    final table = await pumpReportTable(
      tester,
      ReportResult.fromJson({
        'columns': [
          {'key': 'row', 'label': 'Місяць'},
          {
            'key': 'crTotal',
            'label': 'Разом',
            'type': 'amount',
            'group': 'Обороти за кредитом',
          },
          {
            'key': 'closeDr',
            'label': 'Дт',
            'type': 'amount',
            'group': 'Залишок',
          },
          {
            'key': 'closeCr',
            'label': 'Кт',
            'type': 'amount',
            'group': 'Залишок',
          },
        ],
        'rows': [
          {
            'cells': {'row': 'Березень', 'crTotal': '1.00'},
          },
        ],
      }),
    );
    expect(tester.takeException(), isNull);
    expect(table, showsText('Обороти за кредитом'));
    expect(table, showsText('Залишок'));
  });

  testWidgets('the hint of a column is its tooltip', (tester) async {
    final table = await pumpReportTable(tester, journalResult());
    final tips = table.tooltips;
    expect(tips.any((m) => m.startsWith('Рахунок 361')), isTrue);
  });

  testWidgets('the first column stays in place when the table scrolls', (
    tester,
  ) async {
    final table = await pumpReportTable(
      tester,
      journalResult(extraColumns: 12),
      width: 900,
    );
    expect(table.frozenCellCount, greaterThan(0));
    final cell = table.cellAt('0', 'row');
    final before = cell.rect.topLeft;
    final amount = table.cellAt('0', 'cr30_311');
    final amountBefore = amount.rect.topLeft;
    await table.scrollBy(const Offset(-400, 0));
    expect(cell.rect.topLeft, before);
    expect(amount.rect.topLeft.dx, lessThan(amountBefore.dx));
    // The frozen label is painted (and hit) above the scrolled cells.
    final label = table.cellText('0', 'row');
    expect(label.text, '03.03.2025');
    expect(label.isVisible, isTrue);
  });

  testWidgets('a column of account codes is narrow, names get the space', (
    tester,
  ) async {
    final result = ReportResult.fromJson({
      'columns': [
        {'key': 'account', 'label': 'Рахунок', 'type': 'string'},
        {'key': 'name', 'label': 'Найменування', 'type': 'string'},
        {'key': 'closeDr', 'label': 'Сальдо Дт', 'type': 'amount'},
      ],
      'rows': [
        {
          'cells': {'account': '10', 'name': 'Основні засоби'},
          'children': [
            {
              'cells': {'account': '104', 'name': 'Машини та обладнання'},
            },
          ],
        },
      ],
    });
    final table = await pumpReportTable(tester, result);
    final account = table.header('account').size;
    final name = table.header('name').size;
    final amount = table.header('closeDr').size;
    // 80 (the label «Рахунок» is the longest text) + one level of
    // indentation + the expand toggle, but never narrower than the label
    // itself with the room of the sort arrow.
    final label = GridStyle.labelWidth(table.element, 'Рахунок');
    expect(account.width, math.max(116, label));
    // An empty amount column is as narrow as its label allows: «Сальдо» /
    // «Дт» in two lines, never under 84.
    expect(
      amount.width,
      math.max(84, GridStyle.labelWidth(table.element, 'Сальдо Дт')),
    );
    expect(name.width, greaterThan(800));
  });

  testWidgets('an amount column is as wide as its longest value', (
    tester,
  ) async {
    final result = ReportResult.fromJson({
      'columns': [
        {'key': 'name', 'label': 'Найменування', 'type': 'string'},
        {'key': 'dr', 'label': 'Дебет', 'type': 'amount'},
      ],
      'rows': [
        {
          'cells': {'name': 'Рахунки в банках', 'dr': '1099513.23'},
        },
      ],
      'totals': {'dr': '12345678.90'},
    });
    final table = await pumpReportTable(tester, result);
    final amount = table.header('dr').size;
    // Measured in the text of a cell: the widest value, bold as in the totals,
    // plus the padding and the frame of the current cell.
    expect(
      amount.width,
      GridStyle.cellWidth(
        table.element,
        ['12 345 678,90'],
        numeric: true,
        emphasis: true,
      ),
    );
  });
}
