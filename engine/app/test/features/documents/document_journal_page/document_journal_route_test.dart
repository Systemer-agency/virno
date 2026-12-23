// The journal takes what it needs from the address through its route:
// `?status=…&from=…&to=…` is a filter from the address, also when the address
// of the same journal changes. The journal does not depend on the state of the
// router, because that would rebuild it whenever a form opens over it (a third
// of the first frame of opening a document).
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _journal = '/documents?type=trade.sales_invoice';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.list', page([invoiceJson()]))
  ..onValue('doc.get', invoiceJson())
  ..onValue('ui.prefs.set', {'values': <String, Object?>{}});

void main() {
  testWidgets('a form that opens over the journal does not build it anew', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: _journal);
    final builds = DocumentJournalHarness.watchBuilds();
    await app.journal.openSelected();
    expect(app.location, '/documents/$invoiceId');
    expect(app.documentForm.field('counterparty'), isShown);
    builds.stop();
    expect(builds.count, 0);
  });

  testWidgets('a new address of the same journal is its filter', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: _journal);
    expect(rpc.lastParams('doc.list')['status'], isNull);
    app.router.go('$_journal&status=draft&from=2026-03-01&to=2026-03-31');
    await app.screen.settle();
    final asked = rpc.lastParams('doc.list');
    expect(asked['status'], 'DRAFT');
    expect(asked['from'], '2026-03-01');
    expect(asked['to'], '2026-03-31');
  });

  testWidgets('the same filter of the address with another kind keeps its '
      'dates over the saved filter of that kind', (tester) async {
    // Not the working period (March 2026): the saved filter of a kind with
    // none saved.
    const query = '&status=draft&from=2026-01-01&to=2026-01-31';
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '$_journal$query');
    expect(rpc.lastParams('doc.list')['from'], '2026-01-01');
    app.router.go('/documents?type=cash.bank_receipt$query');
    await app.screen.settle();
    final asked = rpc.lastParams('doc.list');
    expect(asked['types'], ['cash.bank_receipt']);
    expect(asked['status'], 'DRAFT');
    expect(asked['from'], '2026-01-01');
    expect(asked['to'], '2026-01-31');
  });

  testWidgets('an address of the journal without a filter drops the filter '
      'of the address before it', (tester) async {
    // Not the working period (March 2026) and drafts only.
    const query = '&status=draft&from=2026-01-01&to=2026-01-31';
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '$_journal$query');
    expect(rpc.lastParams('doc.list')['status'], 'DRAFT');
    app.router.go(_journal);
    await app.screen.settle();
    final asked = rpc.lastParams('doc.list');
    expect(asked['status'], isNull);
    expect(asked['from'], '2026-03-01');
    expect(asked['to'], '2026-03-31');
  });

  testWidgets('an address that drops only the state keeps the dates of the '
      'address', (tester) async {
    const dates = '&from=2026-01-01&to=2026-01-31';
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '$_journal&status=posted$dates',
    );
    expect(rpc.lastParams('doc.list')['status'], 'POSTED');
    app.router.go('$_journal$dates');
    await app.screen.settle();
    final asked = rpc.lastParams('doc.list');
    expect(asked['status'], isNull);
    expect(asked['from'], '2026-01-01');
    expect(asked['to'], '2026-01-31');
  });

  testWidgets('after a filter of the address, an address without one gives '
      'back the filter the person saved, not the working period', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '$_journal&status=draft&from=2026-01-01&to=2026-01-31',
      store: {
        'ui.pref.journal.filter.trade.sales_invoice':
            '{"mode":"custom","from":"2025-01-01","to":"2025-12-31"}',
      },
    );
    expect(rpc.lastParams('doc.list')['from'], '2026-01-01');
    app.router.go(_journal);
    await app.screen.settle();
    final asked = rpc.lastParams('doc.list');
    expect(asked['status'], isNull);
    expect(asked['from'], '2025-01-01');
    expect(asked['to'], '2025-12-31');
  });

  testWidgets('leaving a form opened from the journal for another page '
      'throws nothing (U29: «Error» in the browser on Ctrl+K)', (tester) async {
    // The rows that the journal requests after the form arrive when the journal
    // is already gone, as can happen over the network.
    final hold = Completer<void>();
    var held = false;
    final rpc = _rpc()
      ..on('doc.list', (_) async {
        if (held) await hold.future;
        return page([invoiceJson()]);
      });
    final app = await pumpApp(tester, rpc, location: _journal);
    await app.journal.openSelected();
    expect(app.location, '/documents/$invoiceId');
    held = true;
    // The form leaves together with the journal under it (Ctrl+K → a page, a
    // section of the menu, a new address): the journal, already leaving, must
    // not look for the document of the closed form.
    app.router.go('/settings');
    await app.screen.settle();
    hold.complete();
    await app.screen.settle();
    expect(app.location, startsWith('/settings'));
  });
}
