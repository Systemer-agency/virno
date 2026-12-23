// Answers «чому в картці рахунку окремо зазначено Сальдо Дт»: the running
// balance is a state under «Поточне сальдо», and a closed balance reads «0,00»,
// not an empty cell.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';

/// The account card 361 as `report.run` sends it: the sale of 2 000,00 and
/// its payment, the balances as states.
final _card = ReportResult.fromJson({
  'title': 'Картка рахунку 361 «Розрахунки з вітчизняними покупцями»',
  'columns': [
    {'key': 'date', 'label': 'Дата', 'type': 'DATE'},
    {'key': 'document', 'label': 'Документ', 'type': 'STRING'},
    {'key': 'dr', 'label': 'Дт', 'type': 'STRING'},
    {'key': 'cr', 'label': 'Кт', 'type': 'STRING'},
    {'key': 'debit', 'label': 'Дебет', 'type': 'AMOUNT'},
    {'key': 'credit', 'label': 'Кредит', 'type': 'AMOUNT'},
    {
      'key': 'balDr',
      'label': 'Дт',
      'type': 'AMOUNT',
      'group': 'Поточне сальдо',
      'measure': 'STATE',
    },
    {
      'key': 'balCr',
      'label': 'Кт',
      'type': 'AMOUNT',
      'group': 'Поточне сальдо',
      'measure': 'STATE',
    },
  ],
  'rows': [
    {
      'style': 'TOTAL',
      'cells': {'document': 'Сальдо на початок', 'balDr': '0.00'},
    },
    {
      'cells': {
        'date': '2026-11-05',
        'document': 'Ручна операція 000001',
        'dr': '361',
        'cr': '703',
        'debit': '2000.00',
        'balDr': '2000.00',
      },
    },
    {
      'cells': {
        'date': '2026-11-20',
        'document': 'Ручна операція 000002',
        'dr': '311',
        'cr': '361',
        'credit': '2000.00',
        'balDr': '0.00',
      },
    },
    {
      'style': 'TOTAL',
      'cells': {
        'document': 'Обороти за період',
        'debit': '2000.00',
        'credit': '2000.00',
      },
    },
    {
      'style': 'TOTAL',
      'cells': {'document': 'Сальдо на кінець', 'balDr': '0.00'},
    },
  ],
});

Future<ReportTableHarness> _pump(WidgetTester tester) async {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: ReportTable(
          result: _card,
          collapsed: const {},
          onToggle: (_) {},
          onDrill: (_) {},
          autofocus: false,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(ReportTableHarness.kind);
}

void main() {
  test('the measure of a column is read from the wire', () {
    final byKey = {for (final c in _card.columns) c.key: c};
    expect(byKey['balDr']!.measure, ReportColumnMeasure.state);
    expect(byKey['debit']!.measure, ReportColumnMeasure.flow);
    expect(
      ReportColumn.fromJson({
        'key': 'curAmount',
        'label': 'Сума у валюті',
        'currencyOf': 'currency',
      }).currencyOf,
      'currency',
    );
  });

  testWidgets('a zero balance reads 0,00 in the rows of the balance; '
      'a zero turnover stays blank', (tester) async {
    final table = await _pump(tester);
    expect(table.cell(0, 'balDr').text, Fmt.amount('0.00'));
    expect(table.cell(1, 'balDr').text, Fmt.amount('2000.00'));
    // After the payment the running balance is closed: 0,00.
    expect(table.cell(2, 'balDr').text, Fmt.amount('0.00'));
    expect(table.cell(2, 'debit').text, '');
    expect(table.cell(4, 'balDr').text, Fmt.amount('0.00'));
    expect(table.cell(4, 'balCr').text, '');
    expect(Fmt.amount('0.00'), '0,00');
  });
}
