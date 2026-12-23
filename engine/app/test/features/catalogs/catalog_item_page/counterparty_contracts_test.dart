import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/catalogs/catalog_item_page/counterparty_contracts_panel.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/choice_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'counterparty_contracts_harness.dart';

const _uahId = '0192f000-0000-7000-8000-000000000980';
const _usdId = '0192f000-0000-7000-8000-000000000840';

final _currencies = <JsonMap>[
  {
    'id': _usdId,
    'code': 'USD',
    'name': 'Долар США',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'numericCode': '840'},
  },
  {
    'id': _uahId,
    'code': 'UAH',
    'name': 'Гривня',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'numericCode': '980'},
  },
];

/// The contract with a «Валюта» field, as on the server (core_catalogs).
final _contractType = <String, Object?>{
  ...contractType,
  'fields': [
    ...asJsonList(contractType['fields']),
    {
      'name': 'currency',
      'label': 'Валюта',
      'kind': 'REF',
      'refType': 'currency',
    },
  ],
};

final _currencyType = <String, Object?>{
  'code': 'currency',
  'label': 'Валюта',
  'labelPlural': 'Валюти',
  'fields': [
    {'name': 'numericCode', 'label': 'Цифровий код', 'kind': 'STRING'},
  ],
};

/// Why a role without «Створення» of contracts cannot add one.
const _noCreate =
    'Немає права «Створення» для довідника «Договір». Ваші ролі: Керівник. '
    'Зверніться до адміністратора бази.';

FakeRpc _rpc({bool canCreate = true}) {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      _contractType,
      _currencyType,
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    // The template of a new contract: the server derives its currency from the
    // counterparty (`contract_defaults`), the hryvnia for a resident; the
    // client fills nothing itself.
    ..on(
      'catalog.new',
      (p) => p['type'] == 'contract'
          ? {
              'item': {
                'name': '',
                'data': {'org': p['org'], 'currency': _uahId},
              },
              'repr': {'currency': 'Гривня'},
            }
          : {
              'item': {'name': '', 'data': <String, Object?>{}},
            },
    )
    ..on('catalog.get', (p) {
      final all = [
        ...counterparties,
        ...choiceCounterparties,
        ...contracts,
        ..._currencies,
      ];
      return all.firstWhere((c) => c['id'] == p['id']);
    });
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'currency') {
      final search = '${p['search'] ?? ''}'.toLowerCase();
      return page([
        for (final c in _currencies)
          if ('${c['code']} ${c['name']}'.toLowerCase().contains(search)) c,
      ]);
    }
    if (p['type'] == 'contract' && p['dataIn'] != null) {
      final cps = asJsonList(asJsonMap(p['dataIn'])['counterparty']);
      return {
        ...page([
          for (final c in contracts)
            if (asJsonMap(c['data'])['org'] == p['org'] &&
                cps.contains(asJsonMap(c['data'])['counterparty']))
              c,
        ]),
        // The commands of the list (`catalog.list`).
        if (!canCreate)
          'availableActions': [
            {'id': 'create', 'enabled': false, 'reason': _noCreate},
          ],
      };
    }
    return contractChoiceList(base)(p);
  });
  return rpc;
}

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc, String location) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(location));
  await tester.pumpAndSettle();
  return app;
}

CounterpartyContractsPanelHarness _panel(TestApp app) =>
    app.harness(CounterpartyContractsPanelHarness.kind);

void main() {
  testWidgets('the counterparty card lists its contracts of the organization', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('counterparty', officeId),
    );
    final sent = rpc
        .paramsOf('catalog.list')
        .where((p) => p['type'] == 'contract')
        .single;
    expect(sent['org'], orgId);
    expect(asJsonMap(sent['dataIn'])['counterparty'], [officeId]);
    expect(
      app.screen,
      showsText('Договори з організацією ТОВ «Приклад Трейд»'),
    );
    // The list has both contracts of «Офіс-Центр» with this organization, not
    // the one with «ФОП Петренко» and not the one of «Солодкий світ».
    final panel = _panel(app);
    expect(panel, showsText('Договір поставки № 1'));
    expect(panel, showsText('Договір продажу № 2'));
    expect(panel, hidesText('Договір поставки № 3'));
    expect(panel, hidesText('Договір поставки № 4'));
    // The counterparty is the card itself, so there is no column for it.
    expect(panel, hidesText('Контрагент'));
    expect(panel.table.columns, isNot(contains('Контрагент')));

    // Enter on a contract opens it.
    await panel.table.rowWithText('Договір продажу № 2').select();
    await panel.keys.enter();
    expect(
      app.location,
      AppRoutes.catalogItem('contract', contractOfficeSaleId),
    );
  });

  testWidgets('«Створити договір» opens a new contract of the counterparty '
      'in UAH', (tester) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('counterparty', officeId),
    );
    await _panel(app).newContractButton.tap();
    expect(app.location, newContractOf(officeId));
    final card = app.catalogItem;
    expect(card.meta.code, 'contract');
    expect(card.prefill, {'counterparty': officeId});
    expect(card.field('counterparty'), showsText('ТОВ «Офіс-Центр»'));
    expect(card.field('currency'), showsText('Гривня'));

    await card.field('name').enterText('Договір № 5');
    await card.field('kind').choose('З постачальником');
    rpc.on('catalog.save', (p) {
      final item = asJsonMap(p['item']);
      return {...item, 'id': '0192f000-0000-7000-8000-000000000105'};
    });
    await card.saveAndCloseButton.tap();
    final data = asJsonMap(
      asJsonMap(rpc.lastParams('catalog.save')['item'])['data'],
    );
    expect(data['counterparty'], officeId);
    expect(data['currency'], _uahId);
    expect(data['org'], orgId);
    expect(data['kind'], 'PURCHASE');
    // Back in the counterparty card; its contracts are read again.
    expect(app.location, AppRoutes.catalogItem('counterparty', officeId));
  });

  testWidgets('Ins in the contracts list creates a contract', (tester) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('counterparty', sweetId),
    );
    final panel = _panel(app);
    await panel.table.rowWithText('Договір поставки № 3').select();
    await panel.keys.insertRow();
    expect(app.location, newContractOf(sweetId));
  });

  testWidgets('without the right to create a contract «Створити договір» '
      'and Ins are disabled with the reason', (tester) async {
    final app = await _open(
      tester,
      _rpc(canCreate: false),
      AppRoutes.catalogItem('counterparty', sweetId),
    );
    final panel = _panel(app);
    expect(panel.newContractButton.isEnabled, isFalse);
    expect(panel.newContractButton.tooltip, contains(_noCreate));
    await panel.table.rowWithText('Договір поставки № 3').select();
    await panel.keys.insertRow();
    expect(app.location, AppRoutes.catalogItem('counterparty', sweetId));
    expect(app.screen, showsText(_noCreate));
  });

  testWidgets('a new counterparty has no contracts panel', (tester) async {
    final app = await _open(
      tester,
      _rpc(),
      AppRoutes.newCatalogItem('counterparty'),
    );
    expect(app.catalogItem, isShown);
    expect(_panel(app), isNotShown);
  });

  testWidgets('a currency field already filled keeps its value', (
    tester,
  ) async {
    final app = await _open(
      tester,
      _rpc(),
      AppRoutes.catalogItem('contract', contractOfficeSaleId),
    );
    // The saved contract has no currency, so nothing is put into it.
    final currency = app.catalogItem.field('currency');
    expect(currency, isShown);
    expect(currency, hidesText('Гривня'));
  });
}
