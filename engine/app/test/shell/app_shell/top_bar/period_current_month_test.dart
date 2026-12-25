import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/storage/key_value_store.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// «Поточний місяць» in the month picker of the top bar is the month of the
/// server date (new documents are dated with it).
void main() {
  testWidgets('«Поточний місяць» sets the month of the server date', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      store: const {'session.period': '2025-12'},
    );
    expect(app.shell.periodLabel, 'Грудень 2025');
    final picker = await app.shell.openPeriod();
    // The fixtures' server date is 20.03.2026.
    expect(picker.currentMonthButton.label, 'Поточний місяць (Березень 2026)');
    expect(app.screen, showsText('Поточний місяць (Березень 2026)'));
    await picker.chooseCurrent();
    expect(app.shell.periodLabel, 'Березень 2026');
    expect(app.store.getString(StoreKeys.period), '2026-03');
  });

  testWidgets('without an open base the period is not offered (З-17)', (
    tester,
  ) async {
    final rpc = standardRpc();
    final catalogList = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) {
      if (p['type'] == 'organization') {
        throw const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'Базу не відкрито',
          data: {'kind': 'NO_BASE'},
        );
      }
      return catalogList(p);
    });
    // The help stays in the shell without a database (everything else goes to
    // the login screen).
    final app = await pumpApp(tester, rpc, location: '/help');
    expect(app.screen.periodButton, isNotShown);
    expect(app.screen, hidesTooltip('Наступний місяць'));
  });

  testWidgets('a base without an organization (before the wizard) offers no '
      'period either; it is back once the organization exists '
      '(З-17, Q-28, fix2-a1)', (tester) async {
    final rpc = standardRpc();
    final catalogList = rpc.handlerOf('catalog.list')!;
    var withOrg = false;
    rpc.on('catalog.list', (p) {
      if (p['type'] == 'organization' && !withOrg) {
        // The shape of an empty catalog page.
        return catalogList({...p, 'type': 'no_such_catalog'});
      }
      return catalogList(p);
    });
    final app = await pumpApp(tester, rpc, location: '/admin/base');
    expect(app.screen.periodButton, isNotShown);
    expect(app.screen, hidesTooltip('Наступний місяць'));

    withOrg = true;
    ProviderScope.containerOf(app.shell.baseButton.element)
        .invalidate(organizationsProvider);
    await tester.pumpAndSettle();
    expect(app.screen.periodButton, isShown);
  });
}
