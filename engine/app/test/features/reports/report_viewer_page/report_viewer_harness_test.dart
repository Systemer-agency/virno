// Tests the report viewer through its library harness.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _reportRpc() => standardRpc()
  ..on(
    'report.run',
    (p) => switch (p['code']) {
      'trial_balance' => trialBalanceResult,
      'account_card' => accountCardResult,
      _ => throw const RpcException(
        code: RpcErrorCode.notFound,
        message: 'Звіт не знайдено',
      ),
    },
  );

void main() {
  testWidgets('report: parameters, Сформувати, the table, a drill-down', (
    tester,
  ) async {
    final rpc = _reportRpc();
    final app = await pumpApp(tester, rpc, location: '/reports/trial_balance');
    final report = app.report;
    expect(report.title, 'Оборотно-сальдова відомість');
    expect(report.field('from').text, '01.03.2026');
    expect(report.field('to').text, '31.03.2026');
    expect(report.hasResult, isFalse);

    await report.run();
    expect(
      asJsonMap(rpc.lastParams('report.run')['params'])['from'],
      '2026-03-01',
    );
    final table = report.table;
    expect(table.columns, isNotEmpty);
    expect(table.rowPaths.first, '0');
    expect(table.totals, showsText('Разом'));
    expect(table.totals, showsText('1\u00a0940,00'));
    expect(table, showsText('281'));
    await table.toggle('0');
    expect(table, hidesText('281'));
    await table.toggle('0');

    await table.cellAt('0/0', 'turnDr').tap();
    expect(rpc.count('report.run'), 2);
    expect(report.breadcrumbs, isShown);
    await report.backTo(0);
    expect(report.breadcrumbs, isNotShown);
  });
}
