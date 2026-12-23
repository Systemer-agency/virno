import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// `doc.new {date}` of the form: the working period chooses the date of a
/// new draft; the server date in the fixtures is 2026-03-20.
void main() {
  Future<FakeRpc> open(
    WidgetTester tester, {
    required String period,
    String? lockDate,
  }) async {
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('period.lock.get', {'org': orgId, 'lockDate': lockDate});
    await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
      store: {'session.period': period},
    );
    return rpc;
  }

  testWidgets('a past month: its last day', (tester) async {
    final rpc = await open(tester, period: '2026-02');
    expect(rpc.lastParams('doc.new')['date'], '2026-02-28');
  });

  testWidgets('a future month: its first day', (tester) async {
    final rpc = await open(tester, period: '2026-05');
    expect(rpc.lastParams('doc.new')['date'], '2026-05-01');
  });

  testWidgets('an open month after the lock keeps its date', (tester) async {
    final rpc = await open(tester, period: '2026-02', lockDate: '2026-01-31');
    expect(rpc.lastParams('doc.new')['date'], '2026-02-28');
  });

  testWidgets('a locked day of the month: the first open day after the lock', (
    tester,
  ) async {
    // Today 20.03.2026 is locked up to 25.03.2026.
    final rpc = await open(tester, period: '2026-03', lockDate: '2026-03-25');
    expect(rpc.lastParams('doc.new')['date'], '2026-03-26');
  });

  testWidgets('«Введення залишків необоротних активів» takes the date of the '
      'opening balances, not of the working period', (tester) async {
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('period.lock.get', {'org': orgId, 'lockDate': null})
      ..onValue('meta.documentTypes', [
        ...documentTypes,
        {
          ...salesInvoiceMeta,
          'code': 'assets.opening',
          'label': 'Введення залишків необоротних активів',
          'capabilities': ['ASSET_OPENING'],
        },
      ]);
    final list = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) {
      if (p['type'] != 'organization') return list(p);
      return page([
        for (final o in organizations)
          {
            ...o,
            'data': {
              ...asJsonMap(o['data']),
              'accountingStartDate': '2026-10-01',
            },
          },
      ]);
    });
    await pumpApp(
      tester,
      rpc,
      location: '/documents/new/assets.opening',
      store: {'session.period': '2026-10'},
    );
    // The day before the start of accounting, not 31.10.2026.
    expect(rpc.lastParams('doc.new')['date'], '2026-09-30');
  });

  testWidgets('a closed month leaves the date to the server', (tester) async {
    final rpc = await open(tester, period: '2026-01', lockDate: '2026-01-31');
    expect(rpc.lastParams('doc.new'), {
      'type': 'trade.sales_invoice',
      'org': orgId,
    });
  });
}
