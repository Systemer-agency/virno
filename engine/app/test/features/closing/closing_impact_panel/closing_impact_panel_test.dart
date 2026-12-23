// Tests that «Що зміниться після перезакриття» computes only when the
// accountant asks (`ClosingImpactPanel`): on a full database of the stand the
// trial re-closing of a month takes about a minute and holds the database, so
// the tab must not start it as soon as it opens. «Порахувати» starts it, the
// bar and «<місяць>: крок N з M — <крок>» follow it
// (`closing.impactProgress.get` with the token the call went with), and then
// the report comes.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/closing/closing_api.dart';
import 'package:oblik/features/closing/closing_impact_panel/closing_impact_panel.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fake_jobs.dart';
import '../../../support/fixtures.dart';
import '../closing_fixtures.dart';
import 'closing_impact_panel_harness.dart';

final _october = Period(2026, 10);

JsonMap _status() => {
  'months': [
    monthJson('2026-09', 'CLOSED', lockDate: '2026-09-30'),
    monthJson('2026-10', 'NEEDS_RECLOSE', lockDate: '2026-09-30'),
  ],
};

Future<ClosingImpactPanelHarness> _pump(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  await pumpHost(
    tester,
    ClosingImpactPanel(org: orgId, period: _october, autofocus: true),
    rpc: rpc,
  );
  return ScreenHarness(tester).first(ClosingImpactPanelHarness.kind);
}

void main() {
  testWidgets('the tab does not compute by itself: «Порахувати» starts the '
      'trial re-closing, the progress follows its steps, then the report', (
    tester,
  ) async {
    final answer = Completer<Object?>();
    final rpc = closingRpc(status: _status(), today: '2026-11-14')
      ..on(
        'closing.impact.start',
        (p) => answer.future.then((r) => doneJob('closing.impact.start', r)),
      )
      ..onValue('closing.impactProgress.get', {
        'progress': {
          'period': '2026-10',
          'month': 1,
          'months': 1,
          'done': 11,
          'steps': 44,
          'label': 'Перевірка зарплати',
        },
      });
    final panel = await _pump(tester, rpc);
    expect(rpc.count('closing.impact.start'), 0);
    expect(panel.report.exists, isFalse);
    expect(panel.intro.text, contains('Нічого не зберігається'));
    expect(panel.run.label, contains('Порахувати'));
    expect(panel.run.hasFocus, isTrue);

    // The button's spinner and the bar move while the run is going.
    HarnessSettle.framesOnly();
    await panel.compute();
    final sent = rpc.lastParams('closing.impact.start');
    expect(sent['org'], orgId);
    expect(sent['from'], '2026-10');
    expect(sent['months'], 1);
    final token = sent['progress'];
    expect(token, isA<String>());
    expect(panel.run.isEnabled, isFalse);
    expect(panel.progress.text, 'Готую пробне перезакриття…');
    expect(panel.progressValue, isNull);

    await tester.pump(ClosingImpactRunner.pollEvery);
    await tester.pump();
    expect(rpc.lastParams('closing.impactProgress.get'), {'progress': token});
    expect(
      panel.progress.text,
      'Жовтень 2026: крок 12 з 44 — Перевірка зарплати',
    );
    expect(panel.progressValue, closeTo(11 / 44, 1e-9));

    answer.complete(impactJson(laterChanges: false));
    HarnessSettle.reset();
    await tester.pumpAndSettle();
    expect(panel.run.exists, isFalse);
    expect(panel.progress.exists, isFalse);
    expect(panel.report.trialBalance.cell(0, 'Рахунок'), '281');
    expect(panel.report.trialBalance.cell(1, 'Рахунок'), '632');
    // No more questions after the answer.
    final asked = rpc.count('closing.impactProgress.get');
    await tester.pump(ClosingImpactRunner.pollEvery * 3);
    expect(rpc.count('closing.impactProgress.get'), asked);
  });

  testWidgets('a computation that failed says why, and «Порахувати» tries '
      'again', (tester) async {
    final rpc = closingRpc(status: _status(), today: '2026-11-14')
      ..onError(
        'closing.impact.start',
        const RpcException(code: 1001, message: 'Жовтень 2026 не закрито'),
      )
      ..onValue('closing.impactProgress.get', {'progress': null});
    final panel = await _pump(tester, rpc);
    await panel.compute();
    expect(
      panel.error.text,
      contains(
        'Не вдалося розрахувати, що зміниться після перезакриття: '
        'Жовтень 2026 не закрито',
      ),
    );
    expect(panel.run.isEnabled, isTrue);

    rpc.on(
      'closing.impact.start',
      (p) => doneJob('closing.impact.start', impactJson(laterChanges: false)),
    );
    await panel.compute();
    expect(panel.error.exists, isFalse);
    expect(panel.report.trialBalance.cell(0, 'Рахунок'), '281');
    expect(rpc.count('closing.impact.start'), 2);
  });
}
