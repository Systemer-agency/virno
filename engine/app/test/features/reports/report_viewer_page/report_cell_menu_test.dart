// Checks the menu of a cell in a row whose cells lead to one document
// (`drill_row` of the server): «Відкрити документ рядка» appears once, and not
// beside «Відкрити документ» of the same document; the table's copy entries
// follow it.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _copy = [
  'Копіювати в буфер (Ctrl+C)',
  'Копіювати з заголовками (Ctrl+Shift+C)',
  'Копіювати рядок',
  'Копіювати таблицю (Ctrl+A, Ctrl+Shift+C)',
];

final _doc = {'kind': 'DOCUMENT', 'id': invoiceId};

final _card = <String, Object?>{
  ...accountCardResult,
  'rows': [
    {
      'level': 0,
      'cells': {
        'date': '2026-03-15',
        'document': 'Реалізація РН-000012',
        'cr': '300.00',
      },
      'drill': {'date': _doc, 'document': _doc, 'cr': _doc},
      'drillUnmarked': ['date', 'cr'],
    },
  ],
};

void main() {
  testWidgets('a cell without a drill offers the document of the row once', (
    tester,
  ) async {
    final rpc = standardRpc()..on('report.run', (_) => _card);
    final app = await pumpApp(tester, rpc, location: '/reports/account_card');
    final report = app.harness(ReportViewerHarness.kind);
    await report.run();
    final menu = await report.openCellMenu(0, 'Дебет');
    expect(menu.labels, ['Відкрити документ рядка', ..._copy]);
  });

  testWidgets('a cell that opens the document does not offer it again', (
    tester,
  ) async {
    final rpc = standardRpc()..on('report.run', (_) => _card);
    final app = await pumpApp(tester, rpc, location: '/reports/account_card');
    final report = app.harness(ReportViewerHarness.kind);
    await report.run();
    final menu = await report.openCellMenu(0, 'Кредит');
    expect(menu.labels, ['Відкрити документ', ..._copy]);
  });
}
