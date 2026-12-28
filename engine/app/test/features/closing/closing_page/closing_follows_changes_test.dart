// Tests that «Закриття періоду» follows every change of the database that can
// make a closed month stale, not only the documents: a rate entered for a date
// of a closed month makes the server answer «Потребує перезакриття», and the
// page must not go on showing «Закритий» with «Закрити місяць» disabled until
// Ctrl+Shift+F5.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

void main() {
  /// January closed; the server answers with what [status] currently holds.
  JsonMap januaryClosed() => {
    'months': [monthJson('2026-01', 'CLOSED', lockDate: '2026-01-31')],
  };

  void januaryStale(JsonMap status) =>
      status['months'] = [monthJson('2026-01', 'NEEDS_RECLOSE')];

  JsonMap change(String entity, [String id = 'x']) => {
    'entity': entity,
    'id': id,
    'action': 'CHANGED',
  };

  testWidgets('a rate entered for a date of a closed month: the open page '
      'shows «Потребує перезакриття» and offers «Перезакрити місяць»', (
    tester,
  ) async {
    final status = januaryClosed();
    final rpc = closingRpc(status: status);
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-01');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.monthTitle.text, 'Січень 2026 — Закритий');
    expect(closing.closeButton.isEnabled, isFalse);

    // `rates.set` on 30.01.2026 in another tab or by another accountant
    januaryStale(status);
    app.feed.push(change('RATES', 'USD'));
    await closing.settle();

    expect(closing.monthTitle.text, 'Січень 2026 — Потребує перезакриття');
    expect(closing.month('2026-01'), showsText('Потребує перезакриття'));
    expect(closing.closeButton.isEnabled, isTrue);
    expect(closing.closeButton.label, 'Перезакрити місяць');
    expect(closing.closeButton.tooltip, contains('(Ctrl+Enter)'));
  });

  testWidgets('the page left for the rates and opened again shows the state '
      'of the server, not the one kept for the session', (tester) async {
    final status = januaryClosed();
    final rpc = closingRpc(status: status);
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-01');
    expect(
      app.harness(ClosingPageHarness.kind).monthTitle.text,
      'Січень 2026 — Закритий',
    );

    app.router.go('/settings?tab=rates');
    await tester.pumpAndSettle();
    januaryStale(status);
    app.feed.push(change('RATES', 'USD'));
    await tester.pumpAndSettle();

    app.router.go('/closing?period=2026-01');
    await tester.pumpAndSettle();
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.monthTitle.text, 'Січень 2026 — Потребує перезакриття');
    expect(closing.closeButton.isEnabled, isTrue);
  });

  testWidgets('every input of a closing that is not a document reads the '
      'year again: the policy, the norms, the status of Дія Сіті, the card '
      'of the organization, the costing', (tester) async {
    final rpc = closingRpc(status: januaryClosed());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-01');
    final closing = app.harness(ClosingPageHarness.kind);
    for (final entity in [
      'policy',
      'norms',
      'diiaCityStatus',
      'catalog',
      'inventory.costing',
      'settings',
    ]) {
      final before = rpc.count('closing.month.list');
      app.feed.push(change(entity));
      await closing.settle();
      expect(rpc.count('closing.month.list'), before + 1, reason: entity);
    }
  });

  testWidgets('a preview is not kept past a change of the books: a step not '
      'run yet shows no figures of the base before the change', (tester) async {
    final rpc = closingRpc()
      ..onValue('closing.month.preview', {
        'closed': false,
        'preview': true,
        'steps': [
          {
            'code': 'close_income_expense',
            'label': 'Закриття доходів і витрат',
            'status': 'DONE',
            'movements': 0,
          },
        ],
      });
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.previewButton.tap();
    await closing.resultDialog.closeResult();
    await closing.selectStep('Закриття доходів і витрат');
    expect(
      closing.previewedNote,
      showsTextContaining('За попереднім переглядом: виконано'),
    );

    app.feed.push(change('RATES', 'USD'));
    await closing.settle();
    expect(closing.previewedNote, isNotShown);
    expect(closing.diagnostics, showsText('Крок ще не виконувався'));
  });

  testWidgets('what leaves the books alone does not read the year again: '
      'a sign-in of another user, an attachment, a preference of the '
      'interface, a saved variant of a report', (tester) async {
    final rpc = closingRpc(status: januaryClosed());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-01');
    final closing = app.harness(ClosingPageHarness.kind);
    final before = rpc.count('closing.month.list');
    app.feed.push(change('SESSION', 's1'));
    app.feed.push(change('ATTACHMENT', 'a1'));
    app.feed.push(change('UI_PREFS', ''));
    app.feed.push(change('REPORT_VARIANT', 'v1'));
    await closing.settle();
    expect(rpc.count('closing.month.list'), before);
  });

  testWidgets('a preview outlives a change of the preferences of the '
      'interface: a sort of a table or a width of a panel written by '
      '`ui.prefs.set` keeps it', (tester) async {
    final rpc = closingRpc()
      ..onValue('closing.month.preview', {
        'closed': false,
        'preview': true,
        'steps': [
          {
            'code': 'close_income_expense',
            'label': 'Закриття доходів і витрат',
            'status': 'DONE',
            'movements': 0,
          },
        ],
      });
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.previewButton.tap();
    await closing.resultDialog.closeResult();
    await closing.selectStep('Закриття доходів і витрат');

    app.feed.push(change('UI_PREFS', ''));
    await closing.settle();
    expect(
      closing.previewedNote,
      showsTextContaining('За попереднім переглядом: виконано'),
    );
  });
}
