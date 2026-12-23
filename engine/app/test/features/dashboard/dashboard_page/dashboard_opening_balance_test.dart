import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../closing/closing_fixtures.dart';
import 'dashboard_page_harness.dart';

/// The dashboard: the warning about unbalanced opening
/// balances promised by the setup wizard, a ФОП without account numbers and
/// without the VAT card.
const _nb = ' ';

/// The balance of account 00 that the server returns with the key balances,
/// debit positive: [opening], and its warning ([note], `openingNote`), worded
/// for the kind of the organization.
FakeRpc _rpc({String opening = '0.00', String? note}) => closingRpc()
  ..on('closing.month.list', (_) => compactStatus(statusMarchOpen()))
  ..onValue('doc.list', {'items': <Object?>[], 'total': 0})
  ..onValue('period.lock.get', {'org': orgId, 'lockDate': null})
  ..onValue('vat.deadline.list', <Object?>[])
  ..on(
    'report.keyBalance.list',
    (p) => keyBalancesOf(p['date'], opening: opening, openingNote: note),
  );

/// The warnings of the server (`report.keyBalance.list` `openingNote`).
const _legalNote =
    'Залишки на початок обліку не збалансовані: сальдо рахунку 00 '
    '«Допоміжний рахунок (введення залишків)» на 31.03.2026 — 5${_nb}000,00 Кт '
    '(дебетові залишки більші за кредитові). Перевірте капітал (40, 44) у '
    'документі «Введення залишків».';
const _fopNote =
    'Залишки на початок обліку не збалансовані: дебетові залишки більші за '
    'кредитові на 5${_nb}000,00 грн. Перевірте документ «Введення залишків».';

void main() {
  testWidgets('a balance on account 00 is warned about, with links to the '
      'opening balances and the trial balance of 00', (tester) async {
    // In the setup wizard, only a cash balance of 5 000,00 with «Створити все
    // одно» gives Дт 301 Кт 00 5 000,00, which leaves 00 with 5 000,00 Кт.
    final rpc = _rpc(opening: '-5000.00', note: _legalNote);
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.openingImbalance, isShown);
    expect(dash.openingImbalance, showsText(_legalNote));
    expect(rpc.lastParams('report.keyBalance.list'), {
      'org': orgId,
      'date': '2026-03-31',
      'ifNoneMatch': '-',
    });
    await dash.openingImbalanceTbButton.tap();
    expect(app.location, startsWith('/reports/trial_balance?'));
    expect(app.router.state.uri.queryParameters['account'], '00');

    app.router.go('/');
    await tester.pumpAndSettle();
    await dash.openingImbalanceDocsButton.tap();
    expect(app.location, '/documents?type=opening_balance');
  });

  testWidgets('balanced opening balances: no warning', (tester) async {
    final app = await pumpApp(tester, _rpc());
    expect(app.harness(DashboardPageHarness.kind).openingImbalance, isNotShown);
  });

  testWidgets('a ФОП sees the key balances without account numbers, no VAT '
      'card when not a VAT payer, and the warning without accounts', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(opening: '-5000.00', note: _fopNote),
      store: const {
        'session.period': '2026-03',
        'session.organization': org2Id,
      },
    );
    final dash = app.harness(DashboardPageHarness.kind);
    for (final label in [
      'Каса',
      'Рахунки в банках',
      'Заборгованість покупців',
      'Аванси отримані',
      'Заборгованість постачальникам',
      'Аванси видані',
    ]) {
      expect(dash.balancesCard, showsText(label));
    }
    expect(dash.balancesCard.texts.where(RegExp(r'\(\d+\)').hasMatch), isEmpty);
    expect(dash.vatCard, isNotShown);
    expect(dash.openingImbalance, showsText(_fopNote));
    expect(dash.openingImbalanceTbButton, isNotShown);
  });

  testWidgets('a legal entity keeps the account numbers', (tester) async {
    final app = await pumpApp(tester, _rpc());
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.balancesCard, showsText('Каса (30)'));
    expect(dash.balancesCard, showsText('Заборгованість покупців (36)'));
    expect(dash.vatCard, isShown);
  });
}
