// Tests the impact of a re-closing on «Закриття періоду»: the processor «Вплив
// виправлень минулих періодів» (`/closing?tab=impact`) opens «Що зміниться
// після перезакриття» (the view of `closing.impact.start`) of the first closed
// month that needs a re-closing; the tab next to the steps of a closed month,
// with Alt+PgUp / Alt+PgDn; the dialog of a re-closing says what will change
// before it is confirmed. Also the breakdown table of a diagnostic.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fake_jobs.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

/// January – September closed, October changed after its closing.
JsonMap _octoberStale({List<JsonMap> octoberDiagnostics = const []}) => {
  'months': [
    for (var m = 1; m <= 9; m++)
      monthJson(
        '2026-${m.toString().padLeft(2, '0')}',
        'CLOSED',
        lockDate: '2026-09-30',
        steps: [stepJson('period_checks', 'Перевірки періоду', 'DONE')],
      ),
    monthJson(
      '2026-10',
      'NEEDS_RECLOSE',
      lockDate: '2026-09-30',
      steps: [
        stepJson(
          'payroll.vacation_reserve',
          'Забезпечення виплат відпусток',
          'DONE',
          diagnostics: octoberDiagnostics,
        ),
      ],
    ),
  ],
};

FakeRpc _rpc({JsonMap? impact, JsonMap? status}) {
  final rpc = closingRpc(
    status: status ?? _octoberStale(),
    today: '2026-11-14',
  );
  rpc
    ..on(
      'closing.impact.start',
      (p) => doneJob(
        'closing.impact.start',
        p['months'] == 0
            ? {
                'org': orgId,
                'from': '2026-10',
                'to': null,
                'upToDate': false,
                'months': <Object?>[],
              }
            : impact ?? impactJson(laterChanges: false),
      ),
    )
    ..onValue('closing.impactProgress.get', {'progress': null});
  return rpc;
}

void main() {
  testWidgets('«Вплив виправлень минулих періодів» opens the first month that '
      'needs a re-closing; its impact is computed on «Порахувати»', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/closing?tab=impact');
    final closing = app.harness(ClosingPageHarness.kind);
    // The server names the month without the trial re-closing (`months: 0`),
    // because the trial re-closing of a full database takes about a minute.
    expect(rpc.paramsOf('closing.impact.start'), [
      {'org': orgId, 'months': 0},
    ]);
    expect(closing.monthTitle.text, 'Жовтень 2026 — Потребує перезакриття');
    expect(closing.tabs.selectedLabel, 'Що зміниться після перезакриття');
    expect(closing.impact.exists, isFalse);
    expect(closing.impactPanel.run.hasFocus, isFalse);

    await closing.impactPanel.compute();
    // Only the selected month is sent: with every later month of a full
    // database the dry run takes minutes.
    final sent = rpc.lastParams('closing.impact.start');
    expect(sent['org'], orgId);
    expect(sent['from'], '2026-10');
    expect(sent['months'], 1);
    expect(sent['progress'], isA<String>());
    final tb = closing.impact.trialBalance;
    expect(tb.cell(0, 'Рахунок'), '281');
    expect(tb.cell(1, 'Рахунок'), '632');
    expect(closing.impact.stepsUnchanged.exists, isTrue);

    // Alt+PgUp goes to the steps, Alt+PgDn back to the impact, which is still
    // computed.
    await closing.tabs.previous();
    expect(closing.tabs.selectedLabel, 'Кроки закриття');
    expect(closing.impact.exists, isFalse);
    expect(app.screen, showsText('Забезпечення виплат відпусток'));
    await closing.tabs.next();
    expect(closing.impact.exists, isTrue);
    expect(rpc.count('closing.impact.start'), 2);
  });

  testWidgets('without a month that needs a re-closing the page says so', (
    tester,
  ) async {
    final rpc = _rpc(
      status: {
        'months': [monthJson('2026-01', 'CLOSED', lockDate: '2026-01-31')],
      },
    );
    rpc.onValue(
      'closing.impact.start',
      doneJob('closing.impact.start', {
        'org': orgId,
        'from': null,
        'to': null,
        'upToDate': true,
        'months': <Object?>[],
      }),
    );
    final app = await pumpApp(tester, rpc, location: '/closing?tab=impact');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(
      closing.impactNone.text,
      contains('Закриті місяці не потребують перезакриття'),
    );
  });

  testWidgets('the dialog of a re-closing does not compute by itself: '
      '«Порахувати» there shows what will change before it is confirmed', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-10');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.tabs.selectedLabel, 'Кроки закриття');
    await closing.closeButton.tap();
    final dialog = closing.closeMonthDialog;
    expect(dialog.title, 'Перезакриття місяця: Жовтень 2026');
    expect(rpc.count('closing.impact.start'), 0);
    expect(
      dialog.impactPanel.intro.text,
      contains('Перезакрити можна, не чекаючи'),
    );
    // The focus stays on «Перезакрити місяць».
    expect(dialog.confirmButton.hasFocus, isTrue);
    // Without the report the dialog is as high as its content.
    expect(dialog.dialogSize, DialogSize.medium);
    await dialog.impactPanel.compute();
    expect(dialog.dialogSize, DialogSize.large);
    expect(dialog.impact.trialBalance.cell(0, 'Рахунок'), '281');
    expect(dialog.impact.trialBalance.rowCount, 2);
    expect(rpc.count('closing.month.close'), 0);
    await dialog.dismiss();
    expect(rpc.count('closing.month.close'), 0);
  });

  testWidgets('«Порахувати» pressed with Enter in the dialog hands the focus '
      'to the report, not to the checkbox of the lock date', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-10');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeButton.tap();
    final dialog = closing.closeMonthDialog;
    await dialog.impactPanel.run.focus();
    await dialog.impactPanel.run.press(LogicalKeyboardKey.enter);
    expect(rpc.count('closing.impact.start'), 1);
    expect(dialog.impact.trialBalance.cell(0, 'Рахунок'), '281');
    // The button is gone, and if the focus fell on the next control, Enter
    // would now toggle the lock date.
    expect(dialog.impact.hasFocus, isTrue);
    await dialog.dismiss();
    expect(rpc.count('closing.month.close'), 0);
  });

  testWidgets('the dialog of a re-closing shows the report the tab computed, '
      'without computing it again', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/closing?period=2026-10&tab=impact',
    );
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.impactPanel.compute();
    expect(closing.impact.trialBalance.cell(0, 'Рахунок'), '281');
    await closing.closeButton.tap();
    final dialog = closing.closeMonthDialog;
    expect(dialog.impact.trialBalance.cell(0, 'Рахунок'), '281');
    expect(dialog.impactPanel.run.exists, isFalse);
    expect(rpc.count('closing.impact.start'), 1);
    await dialog.dismiss();
    expect(rpc.count('closing.month.close'), 0);
  });

  testWidgets('a diagnostic of a step shows the table of its breakdown', (
    tester,
  ) async {
    final rpc = _rpc(
      status: _octoberStale(
        octoberDiagnostics: [
          {
            'severity': 'INFO',
            'code': 'payroll.vacation_reserve_inventory_result',
            'message':
                'Інвентаризація резерву відпусток: потрібно 3 660,00 грн',
            'table': {
              'code': 'vacation_reserve_inventory',
              'label': 'Розрахунок потреби в забезпеченні на 31.12.2026',
              'columns': [
                {'key': 'employee', 'label': 'Працівник', 'unit': 'TEXT'},
                {'key': 'days', 'label': 'Невикористані дні', 'unit': 'DAYS'},
                {
                  'key': 'daily',
                  'label': 'Середньоденна',
                  'unit': 'MONEY_EXACT',
                },
                {'key': 'amount', 'label': 'Разом', 'unit': 'MONEY'},
              ],
              'rows': [
                ['Бондаренко О. І.', '10', '200.000000', '2440.00'],
                ['Шевченко Т. Г.', '5', '200.000000', '1220.00'],
              ],
              'totals': {'days': '15', 'amount': '3660.00'},
            },
          },
        ],
      ),
    );
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-10');
    final closing = app.harness(ClosingPageHarness.kind);
    final table = closing.diagnosticTiles.single.table;
    // This is the same table as in the explanation of a calculation.
    expect(table, isA<DsTraceTableHarness>());
    expect(table.columns, [
      'Працівник',
      'Невикористані дні',
      'Середньоденна',
      'Разом',
    ]);
    expect(table.row(0).first, 'Бондаренко О. І.');
    expect(table.row(1).last, '1 220,00');
    expect(table.totals.last, '3 660,00');
  });
}
