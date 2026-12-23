import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// «Акт звірки»: the contract follows the counterparty.
final _reconciliation = <String, Object?>{
  'code': 'trade.reconciliation_act',
  'label': 'Акт звірки взаєморозрахунків',
  'module': 'trade',
  'params': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
    },
    {'name': 'from', 'label': 'Період з', 'kind': 'DATE'},
    {'name': 'to', 'label': 'по', 'kind': 'DATE'},
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
    {
      'name': 'contract',
      'label': 'Договір',
      'kind': 'REF',
      'refType': 'contract',
      'choice': [
        {'param': 'counterparty', 'field': 'counterparty'},
      ],
      'fillFrom': <Object?>[],
      'autoFill': true,
    },
  ],
};

/// «Картка рахунку» with three subconto parameters of the account.
final _accountCard = <String, Object?>{
  'code': 'account_card',
  'label': 'Картка рахунку',
  'module': 'engine',
  'sortable': false,
  'params': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
    },
    {'name': 'from', 'label': 'Період з', 'kind': 'DATE'},
    {'name': 'to', 'label': 'по', 'kind': 'DATE'},
    {'name': 'account', 'label': 'Рахунок', 'kind': 'ACCOUNT'},
    for (final n in [1, 2, 3])
      {
        'name': 'sub$n',
        'label': 'Субконто $n',
        'kind': 'REF',
        'subcontoOf': {'accountField': 'account', 'index': n},
      },
  ],
};

/// «Картка аналітики»: «Значення» takes the kind chosen in «Вид аналітики» (a
/// subconto kind, «Об'єкт витрат» or a type of the organization).
final _subcontoCard = <String, Object?>{
  'code': 'subconto_card',
  'label': 'Картка аналітики',
  'module': 'engine',
  'sortable': false,
  'params': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
    },
    {'name': 'from', 'label': 'Період з', 'kind': 'DATE'},
    {'name': 'to', 'label': 'по', 'kind': 'DATE'},
    {
      'name': 'kind',
      'label': 'Вид аналітики',
      'kind': 'ENUM',
      'analyticTypes': true,
      'enumValues': [
        {'value': 'counterparty', 'label': 'Контрагенти'},
        {'value': 'cost_object', 'label': 'Об\'єкт витрат'},
      ],
    },
    {'name': 'value', 'label': 'Значення', 'kind': 'REF', 'refTypeOf': 'kind'},
  ],
};

/// The organization's types on the date (`analytics.field.list`): the user's
/// «Проєкт» and «Об'єкт витрат», each with its own list in `analytic_object`.
final _orgTypes = {
  'fields': [
    {
      'analyticType': 'user.t1',
      'label': 'Проєкт',
      'values': {'catalog': 'analytic_object', 'subtype': 'user.t1'},
    },
    {
      'analyticType': 'cost_object',
      'label': 'Об\'єкт витрат',
      'values': {'catalog': 'analytic_object', 'subtype': 'cost_object'},
    },
  ],
  'blocks': <Object?>[],
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.reports', [
    for (final r in reportsMeta)
      if (r['code'] != 'account_card') r,
    _reconciliation,
    _accountCard,
    _subcontoCard,
  ])
  ..onValue('meta.subcontoKinds', [
    {'code': 'item', 'label': 'Номенклатура', 'refType': 'item'},
    {'code': 'warehouse', 'label': 'Склади', 'refType': 'warehouse'},
    {'code': 'counterparty', 'label': 'Контрагенти', 'refType': 'counterparty'},
  ]);

final _reconciliationUrl = Uri(
  path: '/reports/trade.reconciliation_act',
  queryParameters: {
    'counterparty': 'cp-1',
    r'counterparty$': 'ТОВ «Альфа»',
    'contract': 'ct-1',
    r'contract$': 'Договір № 5',
  },
).toString();

void main() {
  testWidgets('a drill-down URL may carry the names of references (`sub1\$`)', (
    tester,
  ) async {
    final url = Uri(
      path: '/reports/account_card',
      queryParameters: {
        'account': '361',
        'sub1': 'cp-1',
        r'sub1$': 'ТОВ «Альфа»',
      },
    ).toString();
    final app = await pumpApp(tester, _rpc(), location: url);
    expect(app.screen, showsText('Субконто 1: Контрагенти'));
    expect(app.screen, showsText('ТОВ «Альфа»'));
    expect(app.screen, hidesText('cp-1'));
  });

  testWidgets('a reference passed by id only gets its name from the server', (
    tester,
  ) async {
    // The postings panel of a document opens the card with `sub1` only.
    final asked = <String>[];
    final rpc = _rpc()
      ..on('catalog.get', (p) {
        asked.add('${p['type']}/${p['id']}');
        return {
          'id': p['id'],
          'code': '000001',
          'name': 'ТОВ «Альфа»',
          'isGroup': false,
          'data': <String, Object?>{},
        };
      });
    final url = Uri(
      path: '/reports/account_card',
      queryParameters: {'account': '361', 'sub1': 'cp-1'},
    ).toString();
    final app = await pumpApp(tester, rpc, location: url);
    expect(asked, ['counterparty/cp-1']);
    expect(app.screen, showsText('ТОВ «Альфа»'));
    expect(app.screen, hidesText('cp-1'));
  });

  testWidgets(
    'a parameter field passes the report form as its choice context',
    (tester) async {
      final app = await pumpApp(tester, _rpc(), location: _reconciliationUrl);
      final choice = app.report.field('contract').choice;
      expect(choice, isNotNull);
      final req = choice!();
      expect(req.form, 'report:trade.reconciliation_act');
      expect(req.field, 'contract');
      expect(req.org, orgId);
      expect(req.date, '2026-03-31');
      expect(req.values['counterparty'], 'cp-1');
      expect(req.values.keys.where((k) => k.endsWith(r'$')), isEmpty);
    },
  );

  testWidgets(
    'a new counterparty asks choice.links.calculate and applies its changes',
    (tester) async {
      final rpc = _rpc()
        ..onValue('choice.links.calculate', {
          'changes': [
            {'path': 'contract', 'value': 'ct-9', 'repr': 'Договір № 9'},
          ],
          'notices': [
            {
              'field': 'contract',
              'message': 'Договір замінено: укладено з іншим контрагентом',
            },
          ],
        });
      final app = await pumpApp(tester, rpc, location: _reconciliationUrl);
      expect(app.screen, showsText('Договір № 5'));

      await app.report.field('counterparty').report('cp-2', 'ТОВ «Бета»');

      final sent = rpc.lastParams('choice.links.calculate');
      expect(sent['form'], 'report:trade.reconciliation_act');
      expect(sent['changed'], ['counterparty']);
      expect(sent['org'], orgId);
      expect(asJsonMap(sent['values'])['counterparty'], 'cp-2');
      expect(sent.containsKey('field'), isFalse);
      expect(app.screen, showsText('Договір № 9'));
      expect(app.screen, hidesText('Договір № 5'));
      expect(
        app.screen,
        showsText('Договір замінено: укладено з іншим контрагентом'),
      );

      await app.report.run();
      final params = asJsonMap(rpc.lastParams('report.run')['params']);
      expect(params['counterparty'], 'cp-2');
      expect(params['contract'], 'ct-9');
    },
  );

  testWidgets(
    'without choice.links.calculate the dependent contract is cleared locally',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: _reconciliationUrl);
      await app.report.field('counterparty').report('cp-2', 'ТОВ «Бета»');
      expect(rpc.count('choice.links.calculate'), 1);
      expect(app.screen, hidesText('Договір № 5'));
      await app.report.run();
      final params = asJsonMap(rpc.lastParams('report.run')['params']);
      expect(params.containsKey('contract'), isFalse);
    },
  );

  group('«Значення» of «Картка аналітики» follows «Вид аналітики»', () {
    testWidgets('a type of the organization with its own list: the objects '
        'of that type in «Об\'єкти аналітики», labelled by the type', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('analytics.field.list', _orgTypes);
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/subconto_card?kind=user.t1',
      );
      final value = app.report.field('value');
      expect(value.meta.refType, 'analytic_object');
      expect(value.meta.subtype, 'user.t1');
      expect(value.meta.readOnly, isFalse);
      expect(app.screen, showsText('Значення: Проєкт'));
    });

    testWidgets('«Об\'єкт витрат»: the objects of the type cost_object', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('analytics.field.list', _orgTypes);
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/subconto_card?kind=cost_object',
      );
      final value = app.report.field('value');
      expect(value.meta.refType, 'analytic_object');
      expect(value.meta.subtype, 'cost_object');
      expect(app.screen, showsText('Значення: Об\'єкт витрат'));
    });

    testWidgets('a subconto kind: its catalog, as before', (tester) async {
      final rpc = _rpc()..onValue('analytics.field.list', _orgTypes);
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/subconto_card?kind=counterparty',
      );
      final value = app.report.field('value');
      expect(value.meta.refType, 'counterparty');
      expect(value.meta.subtype, isNull);
    });

    testWidgets('a type the organization does not keep on the date: nothing '
        'to choose — read-only, not the code of the type taken for a catalog', (
      tester,
    ) async {
      final rpc = _rpc()
        ..onValue('analytics.field.list', {
          'fields': <Object?>[],
          'blocks': <Object?>[],
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/subconto_card?kind=cost_object',
      );
      final value = app.report.field('value');
      expect(value.meta.refType, isNot('cost_object'));
      expect(value.meta.readOnly, isTrue);
      expect(app.screen, showsText('Значення: Об\'єкт витрат'));
    });

    testWidgets('a type of the user the organization does not keep on the '
        'date (opened from the card of its value): named by «Види '
        'аналітики», not by its code', (tester) async {
      final rpc = _rpc()
        ..onValue('analytics.field.list', {
          'fields': <Object?>[],
          'blocks': <Object?>[],
        });
      final list = rpc.handlerOf('catalog.list')!;
      rpc.on(
        'catalog.list',
        (p) => p['type'] == 'analytic_type'
            ? page([
                {
                  'id': 'type-channel',
                  'type': 'analytic_type',
                  'code': 'user.t2',
                  'name': 'Канал',
                },
              ])
            : list(p),
      );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/subconto_card?kind=user.t2',
      );
      final value = app.report.field('value');
      expect(value.meta.readOnly, isTrue);
      expect(app.screen, showsText('Значення: Канал'));
      expect(app.screen, isNot(showsText('Значення: user.t2')));
    });
  });

  testWidgets('subconto fields follow the account: only its subconto, '
      'labelled by kind (З-20)', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/account_card',
    );
    // Without an account there are no subconto fields.
    expect(app.screen, hidesTextContaining('Субконто'));

    await app.report.field('account').report('281', null);
    expect(app.screen, showsText('Субконто 1: Номенклатура'));
    expect(app.screen, showsText('Субконто 2: Склади'));
    expect(app.screen, hidesTextContaining('Субконто 3'));

    await app.report.field('account').report('361', null);
    expect(app.screen, showsText('Субконто 1: Контрагенти'));
    expect(app.screen, hidesTextContaining('Субконто 2'));
  });
}
