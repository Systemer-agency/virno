// The key screens of the client, the same in every theme test: a journal with a
// selected row, a document form with its table (the cursor in a cell) and
// entries, a report, a card of the cascade over a form, the interface settings
// and the shell with its menu. The layout test compares their rectangles
// between themes, and the golden test compares their pixels.

import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../features/closing/closing_fixtures.dart';
import '../../features/settings/settings_fixtures.dart';
import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('doc.list', page([invoiceJson()]))
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('report.run', trialBalanceResult)
  ..on('report.keyBalance.list', (p) => demoKeyBalances(p['date']))
  ..on('catalog.get', (p) => counterparties.first);

typedef ThemeScreen = ({
  /// The file name of its golden image.
  String id,
  String name,
  Future<TestApp> Function(WidgetTester, Size, List<Override>) open,
});

final themeScreens = <ThemeScreen>[
  (
    id: 'journal',
    name: 'журнал документів',
    open: (tester, window, overrides) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents?type=trade.sales_invoice',
        window: window,
        overrides: overrides,
      );
      // The selected row of the focused grid: its fill and bar.
      await app.journal.table.select(0);
      return app;
    },
  ),
  (
    id: 'document_form',
    name: 'форма документа з табличною частиною й проводками',
    open: (tester, window, overrides) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
        window: window,
        overrides: overrides,
      );
      await app.documentForm.table('goods').select(0, 'amount');
      return app;
    },
  ),
  (
    id: 'report',
    name: 'звіт',
    open: (tester, window, overrides) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/reports/trial_balance',
        window: window,
        overrides: overrides,
      );
      await app.report.run();
      return app;
    },
  ),
  (
    id: 'card_cascade',
    name: 'картка каскадом над формою',
    open: (tester, window, overrides) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
        window: window,
        overrides: overrides,
      );
      await app.documentForm.field('counterparty').openItem();
      return app;
    },
  ),
  (
    id: 'interface_settings',
    name: 'налаштування інтерфейсу',
    open: (tester, window, overrides) => pumpApp(
      tester,
      settingsRpc(),
      location: '/settings?tab=interface',
      window: window,
      overrides: overrides,
    ),
  ),
  (
    id: 'shell',
    name: 'оболонка з меню',
    // The whole menu beside the page; the other screens have the strip of icons.
    open: (tester, window, overrides) => pumpApp(
      tester,
      _homeRpc(),
      window: window,
      overrides: overrides,
      pinnedMenu: true,
    ),
  ),
];

/// The server of the home page (the cards of the period, the closing and
/// the VAT deadlines answer, not «не підтримується»).
FakeRpc _homeRpc() => closingRpc()
  ..onValue('doc.list', page([invoiceJson()]))
  ..onValue('period.lock.get', {'org': orgId, 'lockDate': null})
  ..onValue('vat.deadline.list', <Object?>[])
  ..onValue('report.run', trialBalanceResult)
  ..on('report.keyBalance.list', (p) => demoKeyBalances(p['date']));
