// Tests a command a module gives a catalog card, such as «Створити бак» that a
// hint names: the card of a saved item shows it, runs its method with
// `{org, id}` and reads the item again.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _command = 'fuel.tank.create';

FakeRpc _rpc() {
  var reads = 0;
  final types = [
    for (final t in catalogTypes)
      if (t['code'] == 'counterparty')
        {
          ...t,
          'actions': [
            {
              'id': _command,
              'label': 'Створити бак',
              'scope': 'ITEM',
              'method': _command,
              'hint': 'Створити склад «Бак <держномер>» і вказати його',
            },
          ],
        }
      else
        t,
  ];
  return standardRpc()
    ..onValue('meta.catalogTypes', types)
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on('catalog.get', (p) {
      reads++;
      final item = counterparties.firstWhere((c) => c['id'] == p['id']);
      // The command changed the item on the server: the second read shows it.
      return reads > 1 ? {...item, 'name': 'Альфа з баком'} : item;
    })
    ..onValue('print.form.list', <Object>[])
    ..onValue(_command, {'id': 'tank-1', 'name': 'Бак АА 0001 АА'});
}

Future<CatalogItemHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app.catalogItem;
}

void main() {
  testWidgets('the card shows the command of the module and runs it with '
      '{org, id}', (tester) async {
    final rpc = _rpc();
    final card = await _open(tester, rpc);
    expect(card.toolbarLabels, contains('Створити бак'));
    await card.commandButton(_command).tap();
    final params = rpc.lastParams(_command);
    expect(params['id'], alphaId);
    expect(params.containsKey('org'), isTrue);
    // The item is read again after the command.
    expect(card, showsText('Альфа з баком'));
  });
}
