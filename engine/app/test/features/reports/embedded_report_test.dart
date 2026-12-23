// Checks a report inside a page (`EmbeddedReport`) on a phone: beside «⊕ ⊖ CSV»
// the title would take four lines, so on a phone it is above the buttons across
// the whole width; in wider windows it is beside them. «⊕ ⊖» are shown only for
// a hierarchy.
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';

import '../../harness_core/harness.dart';
import 'embedded_report_harness.dart';

const _resultJson = {
  'title': 'Розрахунок тестового модуля за листопад 2026 року',
  'columns': [
    {'key': 'name', 'label': 'Показник', 'type': 'string'},
    {'key': 'value', 'label': 'Сума', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'name': 'Нараховано', 'value': '100.00'},
    },
  ],
};

final _result = ReportResult.fromJson(_resultJson);

/// The same with a group row above its nested rows.
final _tree = ReportResult.fromJson({
  'title': 'Розрахунок тестового модуля за листопад 2026 року',
  'columns': [
    {'key': 'name', 'label': 'Показник', 'type': 'string'},
    {'key': 'value', 'label': 'Сума', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'name': 'Нараховано', 'value': '100.00'},
      'children': [
        {
          'cells': {'name': 'Оклад', 'value': '100.00'},
        },
      ],
    },
  ],
});

void main() {
  testWidgets('the notices of the result are over the table, whole '
      '(payroll.payslip.get)', (tester) async {
    final report = await pumpEmbeddedReport(
      tester,
      ReportResult.fromJson({
        ..._resultJson,
        'notices': [
          {
            'field': '',
            'code': 'payroll.payslip_stale',
            'message': 'Нарахування змінено після розрахунку.',
            'fix': {
              'kind': 'ACTION',
              'target': 'METHOD',
              'method': 'payroll.calculate',
              'how': 'Перерахуйте зарплату за місяць.',
            },
          },
        ],
      }),
      size: const Size(1280, 700),
    );
    expect(report.notices.codes, ['payroll.payslip_stale']);
    expect(report.notices.banners.single.details, [
      'Перерахуйте зарплату за місяць.',
    ]);
    final plain = await pumpEmbeddedReport(
      tester,
      _result,
      size: const Size(1280, 700),
    );
    expect(plain.notices.exists, isFalse);
  });

  testWidgets('«Розгорнути все / Згорнути все» only for a hierarchy', (
    tester,
  ) async {
    final flat = await pumpEmbeddedReport(
      tester,
      _result,
      size: const Size(1280, 700),
    );
    expect(flat.expandAllButton, isNotShown);
    expect(flat.collapseAllButton, isNotShown);
    expect(flat.csvButton, isShown);

    final tree = await pumpEmbeddedReport(
      tester,
      _tree,
      size: const Size(1280, 700),
    );
    expect(tree.expandAllButton, isShown);
    expect(tree.collapseAllButton, isShown);
  });

  testWidgets('a phone: the title over the buttons, on one line', (
    tester,
  ) async {
    final report = await pumpEmbeddedReport(
      tester,
      _tree,
      size: WindowSize.phone,
    );
    expect(
      report.title.rect.bottom,
      lessThanOrEqualTo(report.csvButton.rect.top),
    );
    expect(
      report.title.rect.bottom,
      lessThanOrEqualTo(report.expandAllButton.rect.top),
    );
  });

  testWidgets('the desktop: the title beside the buttons', (tester) async {
    final report = await pumpEmbeddedReport(
      tester,
      _result,
      size: const Size(1280, 700),
    );
    expect(report.title.rect.right, lessThan(report.csvButton.rect.left));
    expect(report.title.rect.top, lessThan(report.csvButton.rect.bottom));
  });
}
