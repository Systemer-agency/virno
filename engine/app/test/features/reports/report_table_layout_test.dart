import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_logic.dart';

import '../../harness_core/harness.dart';
import '../../support/app_fonts.dart';

/// «Картка рахунку» in miniature: the balance rows carry their label in
/// the «Документ» column and the amount in «Сальдо Дт» only.
ReportResult _card() => ReportResult.fromJson({
  'title': 'Картка рахунку',
  'columns': [
    {'key': 'date', 'label': 'Дата', 'type': 'date'},
    {'key': 'doc', 'label': 'Документ', 'type': 'string'},
    {'key': 'text', 'label': 'Зміст', 'type': 'string'},
    {'key': 'dr', 'label': 'Дебет', 'type': 'amount'},
    {'key': 'balDr', 'label': 'Сальдо Дт', 'type': 'amount'},
  ],
  'rows': [
    {
      'style': 'TOTAL',
      'cells': {
        'doc': 'Сальдо на початок періоду за рахунком 361 «Розрахунки з вітчизняними покупцями»',
        'balDr': '100.00',
      },
    },
    {
      'cells': {
        'date': '2025-12-05',
        'doc': 'Надходження товарів і послуг НТ-000024 від 05.12.2025',
        'text': 'Надходження товарів',
        'dr': '54000.00',
        'balDr': '54100.00',
      },
    },
  ],
});

void main() {
  // The widths are measured in the text of the program.
  setUpAll(loadAppFonts);
  labelsAreWhole();

  group('layoutReportColumns', () {
    test('a short share is raised to its minimum, the others shrink', () {
      final widths = layoutReportColumns([
        (width: 100, flex: 0, minWidth: 100),
        (width: null, flex: 4, minWidth: 120),
        (width: null, flex: 1, minWidth: 120),
      ], 500);
      // Shares 320 / 80: the second is raised to 120 and the first takes
      // the rest, so the row fits the 500 px exactly.
      expect(widths, [100, 280, 120]);
      expect(widths.fold<double>(0, (a, b) => a + b), 500);
    });

    test('the minimums that do not fit overflow (horizontal scroll)', () {
      final widths = layoutReportColumns([
        (width: 300, flex: 0, minWidth: 300),
        (width: null, flex: 1, minWidth: 120),
        (width: null, flex: 1, minWidth: 120),
      ], 400);
      expect(widths, [300, 120, 120]);
    });

    test('fixed columns only', () {
      expect(layoutReportColumns([(width: 80, flex: 0, minWidth: 80)], 500), [
        80,
      ]);
    });
  });

  testWidgets('a balance row label spills into the empty cells on its right', (
    tester,
  ) async {
    final table = await pumpReportTable(tester, _card(), width: 700);
    final label = table.cellText('0', 'doc');
    expect(
      label.text,
      'Сальдо на початок періоду за рахунком 361 «Розрахунки з вітчизняними покупцями»',
    );
    final cell = table.cellAt('0', 'doc');
    // The text is laid out whole, wider than its own cell.
    expect(label.size.width, greaterThan(cell.size.width - 16));
    // A cell followed by a filled one does not spill.
    final doc = table.cellText('1', 'doc');
    expect(doc.text, 'Надходження товарів і послуг НТ-000024 від 05.12.2025');
    expect(
      doc.size.width,
      lessThanOrEqualTo(table.cellAt('1', 'doc').size.width),
    );
  });

  testWidgets('the label of a group in the first column spills into the empty '
      'cells on its right; the word of the totals row is whole in a narrow '
      'first column', (tester) async {
    const group =
        '104 Машини та обладнання основного і допоміжного виробництва, '
        'придбані за кошти державної підтримки';
    final table = await pumpReportTable(
      tester,
      ReportResult.fromJson({
        'columns': [
          {'key': 'name', 'label': 'Актив', 'type': 'string'},
          {'key': 'note', 'label': 'Метод амортизації', 'type': 'string'},
          {'key': 'sum', 'label': 'Сума', 'type': 'amount'},
        ],
        'rows': [
          {
            'cells': {'name': group, 'sum': '48000.00'},
            'style': 'group',
            'children': [
              {
                'cells': {
                  'name':
                      'Сервер бухгалтерії у серверній кімнаті головного '
                      'офісу',
                  'note': 'Прямолінійний',
                  'sum': '48000.00',
                },
              },
            ],
          },
        ],
        'totals': {'sum': '48000.00'},
      }),
      width: 700,
    );
    final label = table.cellText('0', 'name');
    expect(label.text, group);
    expect(
      label.size.width,
      greaterThan(table.cellAt('0', 'name').size.width - 16),
    );
    // The next cell of the row under it is filled: the name stays in its cell.
    expect(
      table.cellText('0/0', 'name').size.width,
      lessThan(table.cellAt('0/0', 'name').size.width),
    );

    final numbered = await pumpReportTable(
      tester,
      ReportResult.fromJson({
        'columns': [
          {'key': 'no', 'label': '№', 'type': 'int'},
          {'key': 'name', 'label': 'Продавець', 'type': 'string'},
          {'key': 'sum', 'label': 'Сума', 'type': 'amount'},
        ],
        'rows': <Object?>[],
        'totals': {'sum': '0.00'},
      }),
      width: 700,
    );
    expect(numbered.areTotalsCut, isFalse);
  });

  testWidgets('«Картка рахунку» with 11 columns fits a 1280 px window', (
    tester,
  ) async {
    // 1280 minus the side menu: about 1050 px for the table.
    final result = ReportResult.fromJson({
      'columns': [
        {'key': 'date', 'label': 'Дата', 'type': 'date'},
        {'key': 'doc', 'label': 'Документ', 'type': 'string'},
        {'key': 'text', 'label': 'Зміст', 'type': 'string'},
        {'key': 'dr', 'label': 'Дт', 'type': 'string'},
        {'key': 'drSub', 'label': 'Аналітика Дт', 'type': 'string'},
        {'key': 'cr', 'label': 'Кт', 'type': 'string'},
        {'key': 'crSub', 'label': 'Аналітика Кт', 'type': 'string'},
        {'key': 'debit', 'label': 'Дебет', 'type': 'amount'},
        {'key': 'credit', 'label': 'Кредит', 'type': 'amount'},
        {'key': 'balDr', 'label': 'Сальдо Дт', 'type': 'amount'},
        {'key': 'balCr', 'label': 'Сальдо Кт', 'type': 'amount'},
      ],
      'rows': [
        {
          'cells': {
            'date': '2025-12-05',
            'doc': 'Надходження товарів і послуг НТ-000005 від 05.12.2025',
            'text': 'Надходження товарів, НТ-000005',
            'dr': '281',
            'drSub': 'Цукор білий; Основний склад',
            'cr': '631',
            'crSub': 'ТОВ «Солодкий світ»; Договір закупівлі № З-1',
            'credit': '54000.00',
            'balCr': '267600.00',
          },
        },
      ],
      'totals': {'debit': '267600.00', 'credit': '267600.00'},
    });
    final table = await pumpReportTable(tester, result, width: 1050);
    expect(table.scrollsHorizontally, isFalse);
    expect(table.header('balCr').rect.topRight.dx, lessThanOrEqualTo(1050));
  });

  // For both sides, «Стан розрахунків» has totals only for receivables and
  // payables and none for a column, so there is no empty «Разом».
  testWidgets('totals of no column give no «Разом» row', (tester) async {
    ReportResult result(JsonMap totals) => ReportResult.fromJson({
      'title': 'Стан розрахунків з контрагентами',
      'columns': [
        {'key': 'name', 'label': 'Контрагент / договір', 'type': 'string'},
        {'key': 'debt', 'label': 'Заборгованість', 'type': 'amount'},
      ],
      'rows': [
        {
          'cells': {'name': 'Розрахунки з покупцями', 'debt': '153600.00'},
        },
      ],
      'totals': totals,
    });
    final both = await pumpReportTable(
      tester,
      result({'receivable': '153600.00', 'payable': '207600.00'}),
    );
    expect(both.totals, isNotShown);
    final one = await pumpReportTable(tester, result({'debt': '153600.00'}));
    expect(one.totals, isShown);
  });
}

/// «Залишки відпусток»: numeric columns of short values («0») under long
/// labels, on a 1440×900 window (the table is about 1200 px beside the side
/// menu).
ReportResult _vacationBalances() => ReportResult.fromJson({
  'title': 'Залишки відпусток',
  'columns': [
    {'key': 'name', 'label': 'Працівник', 'type': 'string'},
    {'key': 'hired', 'label': 'Дата прийняття', 'type': 'date'},
    {'key': 'countedDays', 'label': 'Днів стажу для відпустки', 'type': 'int'},
    {'key': 'entitled', 'label': 'Належить, к. дн.', 'type': 'int'},
    {'key': 'used', 'label': 'Використано, к. дн.', 'type': 'int'},
    {'key': 'unused', 'label': 'Не використано, к. дн.', 'type': 'int'},
    {'key': 'compensated', 'label': 'Компенсовано, к. дн.', 'type': 'decimal'},
    {
      'key': 'deferred',
      'label': 'Відкладено, к. дн.',
      'hint': 'Відкладено днів щорічної відпустки в період воєнного стану (ст. 12 Закону № 2136-IX), к. дн.',
      'type': 'decimal',
    },
    {'key': 'advance', 'label': 'Надано авансом', 'type': 'decimal'},
  ],
  'rows': [
    {
      'cells': {
        'name': 'Іваненко Олена Петрівна',
        'hired': '2024-03-01',
        'countedDays': 0,
        'entitled': 0,
        'used': 0,
        'unused': 0,
        'compensated': '0',
        'deferred': '0',
        'advance': '0',
      },
    },
  ],
});

void labelsAreWhole() {
  for (final width in [1200.0, 1050.0]) {
    testWidgets('every column label is whole in two lines at $width px', (
      tester,
    ) async {
      final table = await pumpReportTable(
        tester,
        _vacationBalances(),
        width: width,
      );
      for (final column in table.columns) {
        final lines = table.headerLabelLines(column);
        expect(lines.length, lessThanOrEqualTo(2), reason: '«$column»: $lines');
        expect(table.headerLabelCut(column), isFalse, reason: '«$column»');
        expect(
          table.headerLabelBreaksWord(column),
          isFalse,
          reason: '«$column»: $lines',
        );
      }
      // The short label keeps the full name with its norm in the tooltip.
      expect(
        table.headerTooltip('Відкладено, к. дн.'),
        'Відкладено днів щорічної відпустки в період воєнного стану (ст. 12 Закону № 2136-IX), к. дн.',
      );
    });
  }
}
