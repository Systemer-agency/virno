// A fake server of «Довідники → Аналітика» for the tests of its page, a type's
// value list and the rule dialog: the types of the database («Об'єкт витрат» of
// the core, «Напрям бізнесу» of the user, «Підрозділ» from the catalog of
// divisions), the objects of the own lists, the rules of the organization with
// the accounts of the ceiling (`analytics.rule.list`) and `analytics.rule.set`.
// All data is made up.
import 'package:oblik/core/json.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';

const analyticsOrg = orgId;

const costObjectTypeId = '0192f000-0000-7000-8000-0000000a0001';
const directionTypeId = '0192f000-0000-7000-8000-0000000a0002';
const divisionTypeId = '0192f000-0000-7000-8000-0000000a0003';

const alphaObject = '0192f000-0000-7000-8000-0000000b0001';
const betaObject = '0192f000-0000-7000-8000-0000000b0002';
const mobileDirection = '0192f000-0000-7000-8000-0000000b0011';

/// The code of the user's type «Напрям бізнесу».
const directionType = 'user.t1';

final analyticTypes = <JsonMap>[
  {
    'id': costObjectTypeId,
    'code': 'cost_object',
    'name': 'Об\'єкт витрат',
    'data': {
      'nameOne': 'Об\'єкт витрат',
      'nameMany': 'Об\'єкти витрат',
      'values': 'OWN_LIST',
      r'values$': 'Власний список',
      'mayBeCostObject': true,
    },
  },
  {
    'id': directionTypeId,
    'code': directionType,
    'name': 'Напрям бізнесу',
    'data': {
      'nameOne': 'Напрям бізнесу',
      'nameMany': 'Напрями бізнесу',
      'values': 'OWN_LIST',
      r'values$': 'Власний список',
      'mayBeCostObject': false,
    },
  },
  {
    'id': divisionTypeId,
    'code': 'division',
    'name': 'Підрозділ',
    'data': {
      'nameOne': 'Підрозділ',
      'nameMany': 'Підрозділи',
      'values': 'CATALOG',
      r'values$': 'З довідника',
      'catalog': 'division',
      'mayBeCostObject': false,
    },
  },
];

final _objects = <JsonMap>[
  {
    'id': alphaObject,
    'code': '000001',
    'name': 'Альфа: мобільний застосунок',
    'subtype': 'cost_object',
  },
  {
    'id': betaObject,
    'code': '000002',
    'name': 'Бета: сайт',
    'subtype': 'cost_object',
  },
  {
    'id': mobileDirection,
    'code': '000003',
    'name': 'Мобільні',
    'subtype': directionType,
  },
];

/// The catalogs of the analytics and of the divisions (`meta.catalogTypes`).
final _analyticsCatalogs = <JsonMap>[
  {
    'code': 'analytic_type',
    'label': 'Вид аналітики',
    'labelPlural': 'Види аналітики',
    'internalCodes': true,
    'fields': <JsonMap>[],
  },
  {
    'code': 'analytic_object',
    'label': 'Об\'єкт аналітики',
    'labelPlural': 'Об\'єкти аналітики',
    'hierarchical': true,
    'subtyped': true,
    'orgScoped': true,
    'fields': <JsonMap>[],
  },
  {
    'code': 'division',
    'label': 'Підрозділ',
    'labelPlural': 'Підрозділи',
    'orgScoped': true,
    'fields': <JsonMap>[],
  },
];

/// The accounts a type may go on (`ceiling` of `analytics.rule.list`).
final analyticsCeiling = <JsonMap>[
  {
    'account': '23',
    r'account$': 'Виробництво',
    'ceiling': 'COST_OBJECT',
    'norm': 'Об\'єкт витрат і види аналітики (НП(С)БО 16 п. 4)',
  },
  {
    'account': '703',
    r'account$': 'Дохід від реалізації робіт і послуг',
    'ceiling': 'COST_OBJECT',
    'norm': 'Об\'єкт витрат і види аналітики (НП(С)БО 16 п. 4)',
  },
  {
    'account': '92',
    r'account$': 'Адміністративні витрати',
    'ceiling': 'DIMENSIONS',
    'norm': 'Види аналітики обороту без об\'єкта витрат (НП(С)БО 16 п. 17)',
  },
  {
    'account': '361',
    r'account$': 'Розрахунки з вітчизняними покупцями',
    'ceiling': 'DERIVED_ONLY',
    'norm': 'Лише похідна аналітика (Закон № 996-XIV ст. 9 ч. 3)',
  },
];

/// The rules as the server keeps them: «Об'єкт витрат» on 23 and 703 from
/// 01.01.2026, «Напрям бізнесу» on 92 from 01.03.2026.
List<JsonMap> sampleAnalyticsRules() => [
  {
    'analyticType': 'cost_object',
    'name': 'Об\'єкт витрат',
    'validFrom': '2026-01-01',
    'enabled': true,
    'accounts': [
      {'mask': '23', 'presence': 'REQUIRED'},
      {'mask': '703', 'presence': 'REQUIRED'},
    ],
    'default': {'kind': 'NONE'},
    'derivedFromCostObject': false,
  },
  {
    'analyticType': directionType,
    'name': 'Напрям бізнесу',
    'validFrom': '2026-03-01',
    'enabled': true,
    'accounts': [
      {'mask': '92', 'presence': 'ALLOWED'},
    ],
    'default': {'kind': 'VALUE', 'value': mobileDirection},
    'derivedFromCostObject': true,
  },
];

/// The standard server with the types, the objects and the rules; a written
/// edition replaces the rules in force from its date.
FakeRpc analyticsRpc({List<JsonMap>? rules}) {
  var store = rules ?? sampleAnalyticsRules();
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [...catalogTypes, ..._analyticsCatalogs]);
  final list = rpc.handlerOf('catalog.list')!;
  // The latest record of each type up to the date.
  JsonMap inForce(Object? org, Object? date) {
    final byType = <String, JsonMap>{};
    for (final r in store) {
      if ((r['validFrom']! as String).compareTo(date! as String) > 0) continue;
      byType[r['analyticType']! as String] = r;
    }
    return {
      'org': org,
      'date': date,
      'rules': byType.values.toList(),
      'ceiling': analyticsCeiling,
    };
  }

  rpc
    ..on('catalog.list', (p) {
      final items = switch (p['type']) {
        'analytic_type' => analyticTypes,
        'analytic_object' => [
          for (final o in _objects)
            if (p['subtype'] == null || o['subtype'] == p['subtype']) o,
        ],
        _ => null,
      };
      if (items == null) return list(p);
      return page([
        for (final i in items) {...i, 'type': p['type']},
      ]);
    })
    ..on('analytics.rule.list', (p) => inForce(p['org'], p['date']))
    ..on('analytics.rule.set', (p) {
      final from = p['validFrom']! as String;
      final named = (p['rules']! as List).cast<JsonMap>();
      final before = (inForce(p['org'], from)['rules']! as List)
          .cast<JsonMap>();
      store = [
        for (final r in store)
          if ((r['validFrom']! as String).compareTo(from) < 0) r,
        for (final r in named)
          {
            ...r,
            'name': r['analyticType'],
            'validFrom': from,
            'default': r['defaultValue'] == null
                ? {'kind': 'NONE'}
                : {'kind': 'VALUE', 'value': r['defaultValue']},
          },
        // A type enabled before the date and not named is switched off from
        // that date.
        for (final r in before)
          if (r['enabled'] == true &&
              !named.any((n) => n['analyticType'] == r['analyticType']))
            {...r, 'enabled': false, 'validFrom': from, 'accounts': []},
      ];
      return inForce(p['org'], from);
    });
  return rpc;
}

/// The params of «Картка аналітики» as the server gives them: «Вид
/// аналітики» (the subconto kinds and the types of R, `analytic_type`) and
/// «Значення» whose type follows it.
final _entriesParams = <JsonMap>[
  {
    'name': 'org',
    'label': 'Організація',
    'kind': 'REF',
    'refType': 'organization',
  },
  {'name': 'from', 'label': 'З', 'kind': 'DATE', 'required': true},
  {'name': 'to', 'label': 'По', 'kind': 'DATE', 'required': true},
  {
    'name': 'kind',
    'label': 'Вид аналітики',
    'kind': 'ENUM',
    'required': true,
    'enumValues': [
      {'value': 'division', 'label': 'Підрозділи'},
      {'value': 'cost_object', 'label': 'Об\'єкт витрат'},
      {'value': directionType, 'label': 'Напрям бізнесу'},
    ],
  },
  {
    'name': 'value',
    'label': 'Значення',
    'kind': 'REF',
    'refTypeOf': 'kind',
    'required': true,
  },
];

/// «Картка аналітики» of «Мобільні» («Напрям бізнесу»).
final analyticsEntries = <String, Object?>{
  'title': 'Картка аналітики «Напрям бізнесу»: Мобільні',
  'columns': [
    {'key': 'date', 'label': 'Дата', 'type': 'date'},
    {'key': 'document', 'label': 'Документ', 'type': 'string'},
    {'key': 'debit', 'label': 'Дебет', 'type': 'amount'},
  ],
  'rows': [
    {
      'level': 0,
      'cells': {
        'date': '2026-03-10',
        'document': 'Операція ОП-000004',
        'debit': '500.00',
      },
    },
  ],
  'totals': {'debit': '500.00', 'credit': '0.00', 'count': 1},
};

/// [analyticsRpc] with «Проводки» in the card of a value: the server links
/// «Картка аналітики» to the catalog of the own lists (`analytic_object`) and
/// to every catalog of a subconto kind (`related`, `relations.rs`), the menu
/// grants the right to it, `catalog.get` reads the objects and `report.run`
/// returns [report] (the entries by default).
FakeRpc analyticsEntriesRpc({Object? Function(JsonMap)? report}) {
  const link = {
    'kind': 'REPORT',
    'code': 'subconto_card',
    'param': 'value',
    'label': 'Картка аналітики',
  };
  final rpc = analyticsRpc()
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      for (final c in _analyticsCatalogs)
        if (c['code'] == 'analytic_object' || c['code'] == 'division')
          {
            ...c,
            'related': [link],
          }
        else
          c,
    ])
    ..onValue('meta.reports', [
      ...reportsMeta,
      {
        'code': 'subconto_card',
        'label': 'Картка аналітики',
        'module': 'engine',
        'sortable': false,
        'params': _entriesParams,
      },
    ])
    ..onValue('meta.subcontoKinds', [
      {'code': 'division', 'label': 'Підрозділи', 'refType': 'division'},
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on('catalog.get', (p) {
      final o = _objects.firstWhere((o) => o['id'] == p['id']);
      return {...o, 'type': 'analytic_object', 'org': analyticsOrg};
    })
    ..on('doc.list', (_) => {'items': <Object?>[], 'total': 0})
    ..on('report.run', report ?? (_) => analyticsEntries);
  final sections = rpc.handlerOf('meta.sections')!;
  rpc.on('meta.sections', (p) async {
    return [
      for (final s in asJsonList(await sections(p), 'sections'))
        if (asJsonMap(s)['code'] == 'reporting')
          {
            ...asJsonMap(s),
            'groups': [
              ...asJsonList(asJsonMap(s)['groups'], 'groups'),
              {
                'code': 'analytics-reports',
                'label': 'Аналітика',
                'items': [
                  {
                    'kind': 'REPORT',
                    'code': 'subconto_card',
                    'label': 'Картка аналітики',
                  },
                ],
              },
            ],
          }
        else
          s,
    ];
  });
  return rpc;
}
