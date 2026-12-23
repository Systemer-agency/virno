import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'accounts_page_harness.dart';

void main() {
  testWidgets('a double click forms «Картка рахунку» for the working period', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('report.run', accountCardResult);
    final app = await pumpApp(tester, rpc, location: '/accounts');
    final page = app.harness(AccountsPageHarness.kind);
    await page.openAccount('Розрахунки з вітчизняними покупцями');

    expect(app.location, '/reports/account_card?account=361&run=1');
    final sent = rpc.lastParams('report.run');
    expect(sent['code'], 'account_card');
    final params = asJsonMap(sent['params']);
    expect(params['account'], '361');
    // The working period of the session (pumpApp: March 2026).
    expect(params['from'], '2026-03-01');
    expect(params['to'], '2026-03-31');

    // Esc returns to the chart of accounts.
    await app.screen.keys.escape();
    expect(app.location, '/accounts');
  });

  testWidgets('Enter on the selected account opens its card', (tester) async {
    final rpc = standardRpc()..onValue('report.run', accountCardResult);
    final app = await pumpApp(tester, rpc, location: '/accounts');
    await app.screen.keys.enter();
    expect(app.location, '/reports/account_card?account=281&run=1');
    expect(app.report.table.totals, isShown);
  });

  testWidgets('from the search ↓ and Enter go into the table: Enter there '
      'opens the found account (w3-verify: the focus was lost)', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('report.run', accountCardResult);
    final app = await pumpApp(tester, rpc, location: '/accounts');
    final page = app.harness(AccountsPageHarness.kind);
    await page.searchField.tap();
    await page.searchField.search('361', debounce: Duration.zero);
    await app.screen.keys.arrowDown();
    expect(page.table.hasFocus, isTrue);
    await page.searchField.tap();
    await page.searchField.commit();
    expect(page.table.hasFocus, isTrue);
    await app.screen.keys.enter();
    expect(app.location, '/reports/account_card?account=361&run=1');
  });
}
