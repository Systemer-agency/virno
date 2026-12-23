// On a phone the frozen first column of a report is at most a third of the
// table, its text wraps and the row grows to fit it. Otherwise it would take
// half of the phone («Дата» of the book of incomes, «Рядок» of the return) and
// cut its labels. This follows from the shape of the result, with no code of
// any report: the test uses a book of a test module.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';

// The test font draws every letter as a square, so a short label wraps in a
// third of 560 px the way «Наростаючим підсумком з початку року» does in a
// third of 390 px.
const _long = 'Разом за квартал і рік';

/// A book of a test module: dates and the labels of its totals in the
/// first (text) column, three amounts; [rows] pairs of a day and its
/// running total.
ReportResult _book({int rows = 1}) => ReportResult.fromJson({
  'title': 'Книга тестового модуля',
  'columns': [
    {'key': 'day', 'label': 'Дата', 'type': 'string'},
    {'key': 'cash', 'label': 'Готівкою', 'type': 'amount'},
    {'key': 'bank', 'label': 'Безготівково', 'type': 'amount'},
    {'key': 'total', 'label': 'Сума', 'type': 'amount'},
    {'key': 'refund', 'label': 'Повернення', 'type': 'amount'},
    {'key': 'excess', 'label': 'Перевищення', 'type': 'amount'},
  ],
  'rows': [
    for (var i = 0; i < rows; i++) ...[
      {
        'cells': {
          'day': '12.01.2026',
          'cash': '100.00',
          'bank': '4000.00',
          'total': '4100.00',
        },
      },
      {
        'style': 'TOTAL',
        'cells': {
          'day': _long,
          'cash': '100.00',
          'bank': '4000.00',
          'total': '4100.00',
        },
      },
    ],
  ],
});

void main() {
  testWidgets('a phone: the first column is at most a third, its long text '
      'wraps whole and its row grows', (tester) async {
    final table = await pumpReportTable(tester, _book(), width: 560);
    expect(table.scrollsHorizontally, isTrue);
    expect(table.frozenCellCount, greaterThan(0));
    final third = table.visibleWidth * ReportTable.phoneFrozenShare;
    expect(table.cellAt('0', 'day').size.width, lessThanOrEqualTo(third + 0.5));

    expect(table.cellTextLines('1', 'day').length, greaterThan(1));
    expect(table.cellTextCut('1', 'day'), isFalse);
    expect(table.cellTextLines('1', 'day').join().trim(), _long);
    expect(table.cellAt('1', 'day').size.height, greaterThan(DsGrid.rowHeight));
    // A row whose first cell fits on one line keeps the normal row height.
    expect(table.cellAt('0', 'day').size.height, DsGrid.rowHeight);
    // The amounts of the grown row are beside it and as tall as the row.
    expect(
      table.cellAt('1', 'cash').size.height,
      table.cellAt('1', 'day').size.height,
    );
    expect(table.cell(1, 'cash').text.replaceAll(RegExp(r'\s'), ''), '100,00');
  });

  testWidgets('End brings the last of many grown rows in sight', (
    tester,
  ) async {
    final table = await pumpReportTable(tester, _book(rows: 40), width: 560);
    await table.cellAt('0', 'day').tap();
    await table.keys.end();
    final last = table.cellAt('79', 'day');
    expect(last, isShown);
    expect(last.rect.bottom, lessThanOrEqualTo(table.rect.bottom + 0.5));
    expect(last.rect.top, greaterThanOrEqualTo(table.rect.top));
  });

  testWidgets('a desktop: the first column and the rows are as they were', (
    tester,
  ) async {
    final table = await pumpReportTable(tester, _book(), width: 1200);
    expect(table.scrollsHorizontally, isFalse);
    expect(table.cellAt('0', 'day').size.width, greaterThanOrEqualTo(240));
    expect(table.cellTextLines('1', 'day'), [_long]);
    expect(table.cellAt('1', 'day').size.height, DsGrid.rowHeight);
  });

  testWidgets('a tablet held upright keeps one line in the first column', (
    tester,
  ) async {
    final table = await pumpReportTable(tester, _book(), width: 700);
    expect(table.cellAt('1', 'day').size.height, DsGrid.rowHeight);
    expect(table.cellTextLines('1', 'day'), hasLength(1));
  });

  testWidgets('a phone: a first column of short codes is as wide as they '
      'are and leaves its room to the next one', (tester) async {
    final result = ReportResult.fromJson({
      'title': 'Розрахунок тестового модуля',
      'columns': [
        {'key': 'line', 'label': 'Рядок', 'type': 'string'},
        {'key': 'label', 'label': 'Показник', 'type': 'string'},
        {'key': 'value', 'label': 'Сума', 'type': 'amount'},
      ],
      'rows': [
        for (final code in ['01', '14.1', '20'])
          {
            'cells': {
              'line': code,
              'label': 'Показник рядка $code тестового розрахунку',
              'value': '100.00',
            },
          },
      ],
    });
    final table = await pumpReportTable(tester, result, width: 560);
    final third = table.visibleWidth * ReportTable.phoneFrozenShare;
    final line = table.cellAt('0', 'line').size.width;
    expect(line, lessThan(third));
    expect(table.cellAt('0', 'label').size.width, greaterThan(line));
  });
}
