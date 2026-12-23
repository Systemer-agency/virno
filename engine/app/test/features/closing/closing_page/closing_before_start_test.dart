// Tests the months before the start of accounting (`closing.month.list` →
// `before_start`): an organization created by the wizard that starts in October
// is not offered «Закрити 10 місяців» and gets no empty closings for January –
// September.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/closing/closing_api.dart';
import 'package:oblik/features/closing/closing_models.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

/// Accounting from 01.10.2026: January – September before the start.
JsonMap _statusFromOctober({String october = 'OPEN'}) => {
  'accountingStart': '2026-10-01',
  'lockDate': october == 'CLOSED' ? '2026-10-31' : '2026-09-30',
  'months': [
    for (var m = 1; m <= 9; m++)
      monthJson(
        '2026-${m.toString().padLeft(2, '0')}',
        'BEFORE_START',
        lockDate: '2026-09-30',
      ),
    monthJson('2026-10', october, lockDate: '2026-09-30'),
    monthJson('2026-11', 'OPEN', lockDate: '2026-09-30'),
    monthJson('2026-12', 'OPEN', lockDate: '2026-09-30'),
  ],
};

void main() {
  group('logic', () {
    final s = ClosingYearStatus.fromJson(
      2026,
      compactStatus(_statusFromOctober()),
    );

    test('before_start is parsed and is neither closed nor reopenable', () {
      expect(s.accountingStart, '2026-10-01');
      expect(s.month(Period(2026, 1)).status, ClosingMonthStatus.beforeStart);
      expect(ClosingMonthStatus.beforeStart.label, 'До початку обліку');
      expect(ClosingMonthStatus.beforeStart.isClosed, isFalse);
      expect(ClosingMonthStatus.beforeStart.canReopen, isFalse);
      expect(s.counts.accounting, 3);
      expect(s.counts.beforeStart, 9);
    });

    // «Закрито 0 з 3 місяців», not «0 з 12»: the server's counts leave out the
    // months before the start, on «Закриття» and on «Головна» alike.
    test('the count leaves out the months before the start', () {
      expect(closedCountText(s), 'Закрито 0 з 3 місяців');
      expect(accountingStartNote(s), 'облік з 01.10.2026');
    });

    test('a month before the start explains why it is not closed', () {
      expect(
        beforeStartReason(s, Period(2026, 3)),
        'Березень 2026 — до початку обліку (01.10.2026): закривати його не '
        'потрібно',
      );
      expect(previewBlockedReason(s, Period(2026, 3)), isNotNull);
      expect(beforeStartReason(s, Period(2026, 10)), isNull);
      expect(previewBlockedReason(s, Period(2026, 10)), isNull);
    });

    test('the year counts only the months from the start', () {
      expect(yearClosed(s), isFalse);
      expect(yearBeforeStart(s), isFalse);
      final closed = ClosingYearStatus(
        year: 2026,
        counts: const YearCounts(accounting: 3, closed: 3, beforeStart: 9),
        months: [
          for (var m = 1; m <= 12; m++)
            ClosingMonth(
              period: Period(2026, m),
              status: m < 10
                  ? ClosingMonthStatus.beforeStart
                  : ClosingMonthStatus.closed,
            ),
        ],
      );
      expect(yearClosed(closed), isTrue);
      final earlier = ClosingYearStatus(
        year: 2025,
        counts: const YearCounts(beforeStart: 12),
        months: [
          for (var m = 1; m <= 12; m++)
            ClosingMonth(
              period: Period(2025, m),
              status: ClosingMonthStatus.beforeStart,
            ),
        ],
      );
      expect(yearClosed(earlier), isFalse);
      expect(yearBeforeStart(earlier), isTrue);
    });
  });

  testWidgets('tiles show «До початку обліку» and October closes alone', (
    tester,
  ) async {
    final rpc = closingRpc(status: _statusFromOctober(), today: '2027-01-15')
      ..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-10');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.month('2026-01'), showsText('До початку обліку'));
    expect(app.screen, showsTextContaining('Закрито 0 з 3 місяців'));
    expect(app.screen, showsTextContaining('облік з 01.10.2026'));
    await closing.closeButton.tap();
    expect(closing.closeMonthDialog, isShown);
    expect(app.screen, hidesTextContaining('Спершу буде закрито'));
    expect(app.screen, hidesTextContaining('Закрити 10 місяців'));
    await closing.closeMonthDialog.confirm();
    expect(rpc.paramsOf('closing.month.close'), [
      {'org': orgId, 'period': '2026-10', 'lock': true},
    ]);
  });

  testWidgets('a month before the start cannot be closed or previewed', (
    tester,
  ) async {
    final rpc = closingRpc(status: _statusFromOctober());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(app.screen, showsText('Березень 2026 — До початку обліку'));
    expect(closing.monthTitle.text, 'Березень 2026 — До початку обліку');
    expect(closing.beforeStart, isShown);
    for (final (key, button) in [
      ('close-month', closing.closeButton),
      ('preview-month', closing.previewButton),
      ('reopen-month', closing.reopenButton),
    ]) {
      expect(button, isShown, reason: key);
      expect(button.isEnabled, isFalse, reason: key);
    }
    expect(rpc.count('closing.month.close'), 0);
  });
}
