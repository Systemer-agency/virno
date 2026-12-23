// «Назад» on the pages of the program without a browser's button: a page opened
// directly (by its address, Ctrl+K, a link or a reload) goes back to its parent
// in the route tree: a document to the journal of its kind, a catalog item to
// its list, a report to the list of reports. The menu sections have no «←». A
// form with unsaved changes asks, however the user goes back. The test uses the
// generic screens on the suite fixtures; the code under test names no type.
import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/fake_rpc.dart';
import '../support/fixtures.dart';
import '../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.get', invoiceJson())
  ..onValue('doc.list', page([]))
  ..onValue('doc.movements.get', movementsJson)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
  )
  ..onValue('report.run', trialBalanceResult);

void main() {
  for (final (name, window) in [
    ('1280×700', const Size(1280, 700)),
    ('a phone', WindowSize.phone),
  ]) {
    testWidgets('$name: opened directly, «←» leads to the parent — the '
        'document to its journal, the item to its list, the report to the '
        'reports', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: AppRoutes.document(invoiceId),
        window: window,
      );
      final doc = app.screen.page('/documents/:id');
      expect(doc.backButton.tooltip, 'Назад (Esc)');
      await doc.back();
      // The journal of its kind (the type of the document, not a code written
      // here).
      expect(
        app.location,
        AppRoutes.documentJournal(type: invoiceJson()['type']! as String),
      );
      expect(app.screen.page('/documents').backButton, isNotShown);

      app.router.go(AppRoutes.catalogItem('counterparty', alphaId));
      await app.screen.settle();
      await app.screen.page('/catalogs/:type/:id').back();
      expect(app.location, AppRoutes.catalog('counterparty'));
      // A catalog list opened directly goes back to «Довідники».
      await app.screen.page('/catalogs/:type').back();
      expect(app.location, AppRoutes.catalogs);
      expect(app.screen.page('/catalogs').backButton, isNotShown);

      app.router.go(AppRoutes.report('trial_balance'));
      await app.screen.settle();
      await app.screen.page('/reports/:code').back();
      expect(app.location, AppRoutes.reports);

      // The dashboard is a section of the menu.
      app.router.go(AppRoutes.dashboard);
      await app.screen.settle();
      expect(app.screen.page('/').backButton, isNotShown);
    });
  }

  testWidgets('a changed document asks on Alt+← and on the system «назад» '
      'as on «←»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.document(invoiceId),
    );
    final form = app.harness(DocumentFormHarness.kind);
    await form.comment.enterText('Уточнити ціну');

    await app.screen.keys.back();
    expect(form.leaveDialog.title, 'Закрити документ?');
    await form.leaveDialog.stay();
    expect(app.location, AppRoutes.document(invoiceId));
    expect(form.comment.text, 'Уточнити ціну');

    await app.screen.first(PageBackKeysHarness.kind).systemBack();
    expect(form.leaveDialog.title, 'Закрити документ?');
    await form.leaveDialog.discard();
    expect(app.location, startsWith(AppRoutes.documents));
    expect(rpc.count('doc.save'), 0);
  });
}
