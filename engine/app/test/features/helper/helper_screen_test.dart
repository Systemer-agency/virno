// What the helper is told of the screen: nothing of the base without the consent
// of the person.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/helper/helper_screen.dart';
import 'package:oblik/shell/place_actions/place_slots.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_helper.dart';
import '../../support/test_app.dart';

final _party = counterparties.first;
final _id = _party['id']! as String;

void main() {
  testWidgets('without the consent the screen is a kind of page: no name, no '
      'id, no text of a refusal', (tester) async {
    final server = HelperServer(standardRpc());
    server.rpc
      ..on('catalog.get', (_) => _party)
      ..onError(
        'catalog.save',
        RpcException(
          code: RpcErrorCode.validation,
          message: 'Контрагент «${_party['name']}» уже є',
        ),
      );
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.catalogItem('counterparty', _id),
      overrides: server.overrides,
      store: server.store(),
    );
    // As the HTTP client does: the last refusal is read from there.
    server.rpc.diagnostics = app.container.read(clientDiagnosticsProvider);
    final card = app.catalogItem;
    await card.field('edrpou').enterText('123');
    await card.save();

    final told = app.container.read(helperScreenProvider);
    final little = told(data: false);
    expect(little['data'], isFalse);
    expect(little['workingPeriod'], '2026-03');
    expect((little['open']! as Map)['type'], 'counterparty');
    expect((little['lastError']! as Map)['method'], 'catalog.save');
    final text = jsonEncode(little);
    expect(text, isNot(contains(_id)));
    expect(text, isNot(contains(_party['name'])));
    expect(text, isNot(contains('Приклад')));
    expect(text, isNot(contains('123')));

    final all = told(data: true);
    expect((all['open']! as Map)['id'], _id);
    expect((all['organization']! as Map)['name'], contains('Приклад'));
    expect(
      (all['lastError']! as Map)['message'],
      contains(_party['name']! as String),
    );
    expect(jsonEncode((all['open']! as Map)['form']), contains('123'));
  });

  test('the question about a refusal says what the person saw', () {
    final question = explainRefusal(
      RefusalPlace(
        object: PlaceObjectKind.document,
        type: 'invoice',
        method: 'doc.post',
        message: 'Перевірте заповнення полів',
        fields: const [
          RefusalField(message: 'Не вказано склад'),
          RefusalField(message: 'Перевірте заповнення полів'),
        ],
      ),
    );
    expect(question, contains('Перевірте заповнення полів\nНе вказано склад»'));
  });
}
