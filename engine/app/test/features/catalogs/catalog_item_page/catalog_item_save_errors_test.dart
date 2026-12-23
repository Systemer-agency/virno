// Tests that «Записати» of a card which the server rejects both by the generic
// check of a field and by a rule of the card type answers once with all the
// messages (1001, paths `data.<field>`): each is shown at its field, and the
// banner counts them all.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _generic = 'Поле «IBAN»: некоректний IBAN';
const _typeRule = 'Контрагент з ЄДРПОУ 12345678 уже є: «Альфа»';

void main() {
  testWidgets('a card refused by the generic check of one field and by a rule '
      'of the type on another: both messages at their fields', (tester) async {
    final rpc = standardRpc()
      ..onValue('ui.prefs.get', const <String, Object?>{})
      ..on('ui.prefs.set', (_) => null)
      ..on(
        'choice.links.calculate',
        (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
      )
      ..on(
        'catalog.get',
        (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
      )
      ..onError(
        'catalog.save',
        RpcException(
          code: RpcErrorCode.validation,
          message: '$_generic; $_typeRule',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'data.edrpou', 'message': _typeRule},
              {'field': 'data.iban', 'message': _generic},
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.catalogItem('counterparty', alphaId),
    );
    final card = app.catalogItem;
    await card.field('address').enterText('м. Київ');
    await card.save();
    await card.settle();

    expect(rpc.count('catalog.save'), 1);
    expect(card.errorBanner.counter, '2 помилки');
    expect(card.field('edrpou').errorText, _typeRule);
    expect(card.field('iban').errorText, _generic);
  });
}
