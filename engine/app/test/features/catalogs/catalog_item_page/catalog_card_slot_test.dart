// Tests the `catalogCard` slot: the generic card shows what the core and the
// client modules add to the type, the core's first, then the modules in their
// order (`lib/modules.dart`). The modules here are made up for the test; what
// the real ones add is pinned by
// test/features/catalogs/catalog_slots_test.dart.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/features/catalogs/catalog_extensions.dart';
import 'package:oblik/features/catalogs/catalog_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _usdId = '0192f000-0000-7000-8000-000000000840';

final _currencyType = <String, Object?>{
  'code': 'currency',
  'label': 'Валюта',
  'labelPlural': 'Валюти',
  'fields': [
    {'name': 'numericCode', 'label': 'Цифровий код', 'kind': 'STRING'},
  ],
};

final JsonMap _usd = {
  'id': _usdId,
  'code': 'USD',
  'name': 'Долар США',
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'data': {'numericCode': '840'},
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.catalogTypes', [...catalogTypes, _currencyType])
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..onValue('catalog.get', _usd);

ClientModule _module(String name, {bool side = false}) => ClientModule(
  'test_$name',
  label: name,
  contributes: [
    catalogCard.on(
      currencyCatalog,
      CatalogExtension(
        actions: (_) => [
          AppAction(
            id: 'test-$name',
            label: 'Дія $name',
            run: () async => null,
          ),
        ],
        wrap: (_, fields) =>
            KeyedSubtree(key: Key('wrap-$name'), child: fields),
        side: side ? (_) => SizedBox(key: Key('side-$name')) : null,
      ),
    ),
  ],
);

void main() {
  testWidgets('the buttons of the core come first, then those of the '
      'modules in their order; the side panel and the wraps are shown', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/currency/$_usdId',
      modules: [_module('A', side: true), _module('B')],
    );
    final card = app.catalogItem;
    expect(card.ratesButton, isShown);
    final labels = card.toolbarLabels;
    final rates = labels.indexWhere((l) => l.startsWith('Курси валют'));
    final a = labels.indexOf('Дія A');
    final b = labels.indexOf('Дія B');
    expect(rates, isNonNegative);
    expect(a, greaterThan(rates));
    expect(b, greaterThan(a));
    expect(labels.indexWhere((l) => l.startsWith('Записати')), greaterThan(b));
    expect(card.byKey(WidgetHarness.kind, const Key('side-A')), isShown);
    final outer = card.byKey(WidgetHarness.kind, const Key('wrap-B'));
    expect(outer.byKey(WidgetHarness.kind, const Key('wrap-A')), isShown);
  });

  testWidgets('without the modules the card has the core\'s only', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/currency/$_usdId',
      modules: const [],
    );
    final card = app.catalogItem;
    expect(card.ratesButton, isShown);
    expect(card.toolbarLabels.where((l) => l.startsWith('Дія ')), isEmpty);
    expect(card.byKey(WidgetHarness.kind, const Key('wrap-A')), isNotShown);
  });
}
