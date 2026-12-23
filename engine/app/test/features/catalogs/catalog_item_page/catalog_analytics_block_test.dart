// Tests the «Аналітика» block of a card: a card that declares `kind: ANALYTICS`
// shows a field for each type the organization keeps (`analytics.field.list` as
// of today), with the name of the value; an edit goes back into the block the
// server reads (`data.analytics`). A cost address of the wages declares
// «Підрозділ» a hidden part: the wages take the card's personnel «Підрозділ»,
// so the address shows no second one even where the organization keeps
// «Підрозділ» as a type of R on the account.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _project = '0192f000-0000-7000-8000-0000000000b1';

/// «Підрозділ» — a type of R of the organization on 92.
const _divisionType = <String, Object?>{
  'analyticType': 'division',
  'label': 'Підрозділ',
  'labelMany': 'Підрозділи',
  'values': {'source': 'CATALOG', 'catalog': 'division'},
  'accounts': [
    {'mask': '92', 'presence': 'ALLOWED', 'role': 'DIMENSION'},
  ],
  // As the server decides it for each account of the chart.
  'presenceByAccount': [
    {'account': '92', 'presence': 'ALLOWED'},
  ],
};

/// «Проєкт» on 92 too.
const _projectOn92 = <String, Object?>{
  'analyticType': 'projects.project',
  'label': 'Проєкт',
  'labelMany': 'Проєкти',
  'values': {
    'source': 'OWN_LIST',
    'catalog': 'analytic_object',
    'subtype': 'projects.project',
  },
  'accounts': [
    {'mask': '92', 'presence': 'ALLOWED', 'role': 'DIMENSION'},
  ],
  // As the server decides it for each account of the chart.
  'presenceByAccount': [
    {'account': '92', 'presence': 'ALLOWED'},
  ],
};

/// The card with its personnel «Підрозділ» and the cost address of the
/// wages as the server declares it (`wage_address`): the account, the
/// item of expenses and the division hidden.
const _wageFields = <JsonMap>[
  {
    'name': 'division',
    'label': 'Підрозділ',
    'kind': 'REF',
    'refType': 'division',
  },
  {
    'name': 'expense',
    'label': 'Рахунок витрат',
    'kind': 'COST_ADDRESS',
    'parts': [
      {'name': 'account', 'label': 'Рахунок витрат', 'kind': 'ACCOUNT'},
      {
        'name': 'analytics.expense_item',
        'label': 'Стаття витрат',
        'kind': 'REF',
        'refType': 'expense_item',
      },
      {
        'name': 'analytics.division',
        'label': 'Підрозділ',
        'kind': 'REF',
        'refType': 'division',
        'hint': 'З кадрових даних',
        'hidden': true,
        'service': true,
      },
    ],
  },
];

FakeRpc _rpc({
  List<JsonMap>? types,
  List<JsonMap> fields = const [],
  JsonMap data = const {},
}) {
  final alpha = {
    ...counterparties.first,
    'data': {
      ...asJsonMap(counterparties.first['data']),
      'analytics': {'projects.project': _project},
      ...data,
    },
  };
  return standardRpc()
    ..onValue('meta.catalogTypes', [
      for (final t in catalogTypes)
        if (t['code'] == 'counterparty')
          {
            ...t,
            'fields': [
              ...asJsonList(t['fields']),
              {'name': 'analytics', 'label': 'Аналітика', 'kind': 'ANALYTICS'},
              ...fields,
            ],
          }
        else
          t,
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on(
      'analytics.field.list',
      (p) => {
        'org': p['org'],
        'date': p['date'],
        'fields':
            types ??
            [
              {
                'analyticType': 'projects.project',
                'label': 'Проєкт',
                'labelMany': 'Проєкти',
                'values': {
                  'source': 'OWN_LIST',
                  'catalog': 'analytic_object',
                  'subtype': 'projects.project',
                },
                'accounts': <JsonMap>[],
              },
            ],
      },
    )
    ..on(
      'catalog.get',
      (p) => p['id'] == _project
          ? {
              'id': _project,
              'code': '',
              'name': 'Сонячна станція',
              'data': <String, Object?>{},
            }
          : alpha,
    )
    ..on('catalog.save', (p) => asJsonMap(p['item']));
}

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  testWidgets('a type is a field of the card with the name of its value; '
      'emptied and saved — the block goes without it', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final card = app.catalogItem;
    final project = card.field('analytics.projects.project');
    expect(project.label, 'Проєкт');
    expect(project.text, 'Сонячна станція');
    expect(card.field('analytics').exists, isFalse);

    await project.clear();
    await card.save();
    final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(asJsonMap(saved['data'])['analytics'], isNull);
  });

  testWidgets('no type switched on: no field', (tester) async {
    final app = await _open(tester, _rpc(types: const []));
    final card = app.catalogItem;
    expect(card.field('analytics.projects.project').exists, isFalse);
    expect(card.field('analytics').exists, isFalse);
  });

  testWidgets('the cost address of the wages shows no second «Підрозділ»: '
      'the division is the personnel one, the other types of R stay', (
    tester,
  ) async {
    final rpc = _rpc(
      types: const [_divisionType, _projectOn92],
      fields: _wageFields,
      data: const {
        'expense': {'account': '92'},
      },
    );
    final app = await _open(tester, rpc);
    final card = app.catalogItem;
    expect(card.field('expense.account').exists, isTrue);
    // «Підрозділ» the organization keeps on 92: no field in the address
    expect(card.field('expense.analytics.division').exists, isFalse);
    // The card's personnel «Підрозділ» is the only one.
    expect(card.field('division').exists, isTrue);
    expect(card.field('division').label, 'Підрозділ');
    // A type of R that the address does not hide stays one of its fields.
    expect(card.field('expense.analytics.projects.project').exists, isTrue);
  });
}
