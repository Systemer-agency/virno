import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/reports/report_xlsx.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets(
    '«XLSX» of any report calls print.reportXlsx and saves the file',
    (tester) async {
      final saved = <(String, List<int>, String)>[];
      final rpc = standardRpc()
        ..onValue('report.variant.list', const <Object>[])
        ..on(
          'report.run',
          (p) => p['code'] == 'trial_balance' ? trialBalanceResult : null,
        )
        ..onValue('print.reportXlsx', {
          'fileName': 'trial_balance_2026-03-31.xlsx',
          'contentType': xlsxContentType,
          'base64': base64Encode([0x50, 0x4b, 3, 4]),
          'rows': 3,
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/trial_balance',
        overrides: [
          bytesSaverProvider.overrideWithValue((
            name,
            bytes, {
            String mimeType = '',
          }) async {
            saved.add((name, bytes, mimeType));
            return 'Файл збережено: $name';
          }),
        ],
      );
      final report = app.harness(ReportViewerHarness.kind);
      final button = report.xlsxButton;
      expect(button.look, ButtonLook.outlined);
      expect(
        button.isEnabled,
        isFalse,
        reason: 'nothing to export before the report is formed',
      );
      await report.generate();
      await button.tap();
      final p = rpc.lastParams('print.reportXlsx');
      expect(p['code'], 'trial_balance');
      // The rows are in the order of the server, so no screen order is sent.
      expect(p.containsKey('rowOrder'), isFalse);
      expect(asJsonMap(p['params'])['org'], orgId);
      expect(asJsonMap(p['params']).keys.any((k) => k.endsWith(r'$')), isFalse);
      expect(saved.single.$1, 'trial_balance_2026-03-31.xlsx');
      expect(saved.single.$2, [0x50, 0x4b, 3, 4]);
      expect(saved.single.$3, xlsxContentType);
      expect(
        app.screen,
        showsText('Файл збережено: trial_balance_2026-03-31.xlsx'),
      );
    },
  );

  testWidgets('«XLSX» of a sorted report sends the order of the screen, as '
      'the CSV and the print follow it', (tester) async {
    final rpc = standardRpc()
      ..onValue('report.variant.list', const <Object>[])
      ..on(
        'report.run',
        (p) => p['code'] == 'trial_balance' ? trialBalanceResult : null,
      )
      ..onValue('print.reportXlsx', {
        'fileName': 'trial_balance_2026-03-31.xlsx',
        'contentType': xlsxContentType,
        'base64': base64Encode([0x50, 0x4b, 3, 4]),
        'rows': 3,
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance',
      overrides: [
        bytesSaverProvider.overrideWithValue(
          (name, bytes, {String mimeType = ''}) async => 'Файл збережено',
        ),
      ],
    );
    final report = app.harness(ReportViewerHarness.kind);
    await report.generate();
    // «Оборот Дт» ↓: 361 (1 440) before 28 (500) with its 281
    await report.table.sortBy('Оборот Дт');
    await report.table.sortBy('Оборот Дт');
    await report.xlsxButton.tap();
    expect(rpc.lastParams('print.reportXlsx')['rowOrder'], ['1', '0', '0/0']);
  });

  testWidgets('notices of a result are shown over the table', (tester) async {
    final rpc = standardRpc()
      ..onValue('report.variant.list', const <Object>[])
      ..on(
        'report.run',
        (p) => {
          ...trialBalanceResult,
          'notices': [
            {
              'field': '',
              'message': 'Показано перші 5 000 рядків із 7 412. Звузьте відбір',
            },
          ],
        },
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance?run=1',
    );
    expect(app.report.notices, [
      'Показано перші 5 000 рядків із 7 412. Звузьте відбір',
    ]);
    expect(app.screen, showsTextContaining('Показано перші 5 000 рядків'));
  });
}
