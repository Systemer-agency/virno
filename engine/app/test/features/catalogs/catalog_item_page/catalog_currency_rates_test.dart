// Tests that the card of a currency leads to the NBU rates of that currency: an
// accountant used to BAS looks for the rates in the currency card, and the card
// of «Євро» must not open the rates of the first currency, the dollar.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _usdId = '0192f000-0000-7000-8000-000000000840';
const _eurId = '0192f000-0000-7000-8000-000000000978';

JsonMap _currency(String id, String code, String name, String numeric) => {
  'id': id,
  'code': code,
  'name': name,
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'data': {'numericCode': numeric},
};

final _items = {
  _usdId: _currency(_usdId, 'USD', 'Долар США', '840'),
  _eurId: _currency(_eurId, 'EUR', 'Євро', '978'),
};

final _currencyType = <String, Object?>{
  'code': 'currency',
  'label': 'Валюта',
  'labelPlural': 'Валюти',
  'fields': [
    {'name': 'numericCode', 'label': 'Цифровий код', 'kind': 'STRING'},
  ],
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.catalogTypes', [...catalogTypes, _currencyType])
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on('catalog.get', (p) => _items[p['id']]);

void main() {
  for (final (id, code) in [(_usdId, 'USD'), (_eurId, 'EUR')]) {
    testWidgets('«Курси валют» of the card of $code opens the rates of $code', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: AppRoutes.catalog('currency'),
      );
      unawaited(app.router.push(AppRoutes.catalogItem('currency', id)));
      await tester.pumpAndSettle();
      final card = app.catalogItem;
      expect(card, isShown);
      expect(card.ratesButton, showsText('Курси валют'));
      await card.ratesButton.tap();
      expect(app.location, '/settings?tab=rates&currency=$code');
      expect(app.location, AppRoutes.exchangeRatesOf(code));
    });
  }
}
