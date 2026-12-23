// Module panels on the dashboard come from the slot dashboardPanel: the tax
// invoice registration panel of vat sits beside the unposted documents, and the
// single tax panel of fop above the key balances. Without a module its panel is
// absent and its methods are not called. The fop panel follows «Оновити» and
// the changes the dashboard follows
// (test/core/modules/module_screens_probe_test.dart checks the screens
// themselves against a recorded snapshot).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../closing/closing_fixtures.dart';
import 'dashboard_page_harness.dart';

List<ClientModule> _without(String code) => [
  for (final m in clientModules)
    if (m.code != code) m,
];

FakeRpc _rpc() => closingRpc()
  ..on('doc.list', (_) => {'items': <Object?>[], 'total': 0})
  ..onValue('period.lock.get', {'org': orgId, 'lockDate': null})
  ..onValue('vat.deadline.list', <Object?>[])
  ..onValue('fop.status.get', {
    'date': '2026-03-20',
    'payer': true,
    'label': 'платник єдиного податку 3 групи, ставка 5 %',
  })
  ..onValue('fop.calendar.get', <Object?>[]);

/// A ФОП on the single tax (the second organization).
FakeRpc _fopRpc() {
  final rpc = _rpc();
  final catalogs = rpc.handlerOf('catalog.list')!;
  return rpc..on('catalog.list', (p) async {
    if (p['type'] != 'organization') return catalogs(p);
    return page([
      {
        'id': org2Id,
        'code': '0002',
        'name': 'ФОП Петренко',
        'isGroup': false,
        'deletionMark': false,
        'data': {
          'kind': 'FOP',
          'edrpou': '1234567890',
          'taxSystem': 'SINGLE_3',
          'vatPayer': false,
        },
      },
    ]);
  });
}

const _fopStore = {'session.period': '2026-03', 'session.organization': org2Id};

void main() {
  testWidgets('a VAT payer sees the registration of tax invoices', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.vatCard, isShown);
    expect(rpc.lastParams('vat.deadline.list'), {
      'org': orgId,
      'from': '2026-02-01',
      'to': '2026-03-31',
    });
    expect(app.screen.hasId('action:dashboard-fop-open'), isFalse);
    expect(rpc.count('fop.status.get'), 0);
  });

  testWidgets('without vat: no registration of tax invoices, no '
      'vat.deadline.list', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, modules: _without('vat'));
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.unpostedCard, isShown);
    expect(dash.vatCard, isNotShown);
    expect(app.screen.hasId('action:dash-vat-open'), isFalse);
    await dash.refreshByKey();
    expect(rpc.count('vat.deadline.list'), 0);
  });

  testWidgets('a ФОП sees the single tax; «Оновити» and a lock of the '
      'period ask it again', (tester) async {
    final rpc = _fopRpc();
    final app = await pumpApp(tester, rpc, store: _fopStore);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(app.screen.hasId('action:dashboard-fop-open'), isTrue);
    expect(dash.vatCard, isNotShown);
    expect(rpc.count('vat.deadline.list'), 0);
    final status = rpc.count('fop.status.get');
    final calendar = rpc.count('fop.calendar.get');
    await dash.refreshByKey();
    expect(rpc.count('fop.status.get'), status + 1);
    expect(rpc.count('fop.calendar.get'), calendar + 1);
    // The panel follows a lock of the period itself (reloadOnChanges).
    app.feed.push({'entity': 'PERIOD', 'id': org2Id, 'action': 'LOCKED'});
    await tester.pumpAndSettle();
    expect(rpc.count('fop.status.get'), status + 2);
    expect(rpc.count('fop.calendar.get'), calendar + 2);
  });

  testWidgets('without fop: no single tax, no fop.*', (tester) async {
    final rpc = _fopRpc();
    final app = await pumpApp(
      tester,
      rpc,
      store: _fopStore,
      modules: _without('fop'),
    );
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.balancesCard, isShown);
    expect(app.screen.hasId('action:dashboard-fop-open'), isFalse);
    await dash.refreshByKey();
    app.feed.push({'entity': 'PERIOD', 'id': org2Id, 'action': 'LOCKED'});
    await tester.pumpAndSettle();
    expect(rpc.count('fop.status.get'), 0);
    expect(rpc.count('fop.calendar.get'), 0);
  });
}
