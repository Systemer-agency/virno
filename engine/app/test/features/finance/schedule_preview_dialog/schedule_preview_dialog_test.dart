// Tests the preview of a schedule of payments on its own: the rows and totals
// that the server calculated, «Створити графік (Ctrl+Enter)» only for a saved
// contract, and Esc closing without an action.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/finance/finance_api.dart';
import 'package:oblik/features/finance/schedule_preview_dialog/schedule_preview_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import 'schedule_preview_dialog_harness.dart';

/// 90 000.00 at 12 % a year, act/365, three monthly payments of 30 000.00
/// (the server's numbers; the client only shows them).
final _schedule = FinanceSchedule.fromJson(const {
  'rows': [
    {
      'date': '2026-02-15',
      'days': 31,
      'principal': '30000.00',
      'interest': '917.26',
      'total': '30917.26',
      'balance': '60000.00',
    },
    {
      'date': '2026-03-15',
      'days': 28,
      'principal': '30000.00',
      'interest': '552.33',
      'total': '30552.33',
      'balance': '30000.00',
    },
    {
      'date': '2026-04-15',
      'days': 31,
      'principal': '30000.00',
      'interest': '305.75',
      'total': '30305.75',
      'balance': '0.00',
    },
  ],
  'totals': {
    'principal': '90000.00',
    'interest': '1775.34',
    'total': '91775.34',
  },
});

Future<DialogAnswer<SchedulePreviewAction>> _open(
  WidgetTester tester, {
  bool canCreate = false,
  String contract = 'Кредитний договір № 7',
}) => openDialog<SchedulePreviewAction>(
  tester,
  (c) => showSchedulePreviewDialog(
    c,
    schedule: _schedule,
    contract: contract,
    canCreate: canCreate,
  ),
);

void main() {
  testWidgets('the rows and the totals; a saved contract creates the '
      'schedule with Ctrl+Enter', (tester) async {
    final answer = await _open(tester, canCreate: true);
    final preview = ScreenHarness(tester)
        .first(SchedulePreviewDialogHarness.kind);
    expect(
      preview.title,
      'Графік платежів: Кредитний договір № 7 (попередньо)',
    );
    final rows = preview.first(DenseTableHarness.kind);
    expect(rows.rowCount, 3);
    expect(rows.columnTexts('Відсотки'), ['917,26', '552,33', '305,75']);
    expect(preview.totals, showsText('Платежів: 3'));
    expect(preview.totals, showsText('Відсотки: 1 775,34'));
    expect(preview.createButton, isShown);

    await preview.submit();
    expect(answer.value, SchedulePreviewAction.create);
  });

  testWidgets('an unsaved contract: no «Створити графік», Esc closes', (
    tester,
  ) async {
    final answer = await _open(tester, contract: ' ');
    final preview = ScreenHarness(tester)
        .first(SchedulePreviewDialogHarness.kind);
    expect(preview.title, 'Графік платежів (попередньо)');
    expect(preview.createButton, isNotShown);
    expect(preview, showsTextContaining('спершу запишіть договір'));
    await preview.keys.escape();
    expect(answer.closed, isTrue);
    expect(answer.value, isNull);
  });
}
