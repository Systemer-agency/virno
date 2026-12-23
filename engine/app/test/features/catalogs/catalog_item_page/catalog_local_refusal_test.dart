// Tests that a card of a catalog item which rejects «Записати» by the rules of
// its type (a required field is empty) puts the rejection into the last error
// of the screen context, as the form of a document does: `local: true`,
// `catalog.save`, 1001, `data.<field>`.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/routes.dart';
import 'package:oblik/shell/screen_context.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
  );

void main() {
  testWidgets('an empty required field of the card: local, catalog.save, '
      '1001, data.edrpou', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.catalogItem('counterparty', alphaId),
    );
    final card = app.catalogItem;
    await card.field('edrpou').enterText('');
    await card.save();
    expect(rpc.count('catalog.save'), 0, reason: 'nothing is sent');
    final error = app.container.read(screenContextProvider).read().lastError!;
    expect(error.local, isTrue);
    expect(error.method, 'catalog.save');
    expect(error.code, RpcErrorCode.validation);
    expect(error.message, card.errorBanner.message);
    expect([for (final f in error.fields) f.fieldPath], ['data.edrpou']);
  });
}
