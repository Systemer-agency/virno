// Checks that no header label and no sum is cut in the program's fonts at 1280
// and 1920 px. Otherwise the two-line labels of «Книга обліку доходів» would
// lose the lower half of their second line (a header of constant height shorter
// than two lines of text), and a sum wider than the char-count estimate of its
// column would end with «…».
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';

import '../../harness_core/clipping.dart';
import '../../support/app_fonts.dart';
import 'report_table_harness.dart';

ReportResult _book() => ReportResult.fromJson({
  'title': 'Книга обліку доходів',
  'columns': [
    {'key': 'date', 'label': 'Дата', 'type': 'date'},
    {'key': 'docs', 'label': 'Первинні документи', 'type': 'string'},
    {'key': 'party', 'label': 'Контрагент', 'type': 'string'},
    {'key': 'income', 'label': 'Сума доходу, грн', 'type': 'amount'},
    {
      'key': 'refund',
      'label': 'Повернення коштів (передоплати), грн',
      'type': 'amount',
    },
    {'key': 'rate15', 'label': 'Дохід за ставкою 15 %, грн', 'type': 'amount'},
    {
      'key': 'passive',
      'label': 'Довідково: пасивні доходи, грн',
      'type': 'amount',
    },
  ],
  'rows': [
    for (var i = 1; i <= 12; i++)
      {
        'cells': {
          'date': '2026-03-${i.toString().padLeft(2, '0')}',
          'docs': 'Прибутковий касовий ордер ПКО-0000$i від $i.03.2026',
          'party': 'ТОВ «Торговельний дім «Південний Буг»»',
          'income': '12345678901.23',
          'refund': '1234567.89',
          'rate15': '9876543.21',
          'passive': '123456.78',
        },
      },
  ],
  'totals': {'income': '148148146814.76'},
});

void main() {
  setUpAll(loadAppFonts);
  for (final width in const [1280.0 - 201, 1920.0 - 201]) {
    testWidgets('«Книга обліку доходів» at ${width.round()} px: no label of '
        'the header and no sum is cut', (tester) async {
      final table = await pumpReportTable(tester, _book(), width: width);
      final cut = [
        for (final c in table.clippedTexts())
          if (c.header || RegExp(r'^[\d  ,.-]+$').hasMatch(c.text.trim())) c,
      ];
      expect(cut, isEmpty);
    });
  }
}
