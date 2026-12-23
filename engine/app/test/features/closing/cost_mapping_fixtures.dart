// A fake server for «Відповідність витрат класу 8» (`costs.mapping.list` /
// `costs.mapping.set`, the dated information register `cost_mapping`), used by
// the tests of its page and dialog: the expense items, the divisions, the
// accounts 23, 91–94 and the row records. All data are made up.
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';

const costMappingOrg = orgId;

const rentItem = '0192f000-0000-7000-8000-00000000e001';
const adsItem = '0192f000-0000-7000-8000-00000000e002';

/// A group of expense items: a row for a group applies to every item in it.
const officeGroup = '0192f000-0000-7000-8000-00000000e010';
const adminDivision = '0192f000-0000-7000-8000-00000000d001';
const shopDivision = '0192f000-0000-7000-8000-00000000d002';

final _expenseItems = <JsonMap>[
  {'id': rentItem, 'code': '000001', 'name': 'Оренда офісу'},
  {'id': adsItem, 'code': '000002', 'name': 'Реклама'},
  {
    'id': officeGroup,
    'code': '000010',
    'name': 'Витрати офісу',
    'isGroup': true,
  },
];

final _divisions = <JsonMap>[
  {'id': adminDivision, 'code': '000001', 'name': 'Адміністрація'},
  {'id': shopDivision, 'code': '000002', 'name': 'Магазин на Подолі'},
];

/// The type «Проєкт» of the organization (kept on 93) and its value.
const projectType = 'user.t1';
const pocketProject = '0192f000-0000-7000-8000-00000000a001';

final _projects = <JsonMap>[
  {'id': pocketProject, 'code': '', 'name': 'Кишеня', 'subtype': projectType},
];

/// `analytics.field.list` of the organization: «Проєкт» on 93 alone.
final costMappingAnalyticsFields = <JsonMap>[
  {
    'analyticType': projectType,
    'label': 'Проєкт',
    'labelMany': 'Проєкти',
    'values': {
      'source': 'OWN_LIST',
      'catalog': 'analytic_object',
      'subtype': projectType,
    },
    'accounts': [
      {'mask': '93', 'presence': 'ALLOWED', 'role': 'DIMENSION'},
    ],
    'presenceByAccount': [
      {'account': '93', 'presence': 'ALLOWED'},
    ],
  },
];

final _accounts = <JsonMap>[
  {'code': '23', 'name': 'Виробництво', 'kind': 'A'},
  {'code': '91', 'name': 'Загальновиробничі витрати', 'kind': 'A'},
  {'code': '92', 'name': 'Адміністративні витрати', 'kind': 'A'},
  {'code': '93', 'name': 'Витрати на збут', 'kind': 'A'},
];

/// `meta.infoRegisters` with `cost_mapping` (engine `costs/mapping.rs`;
/// scenario `closing/cost-mapping-dated-rows`): the dimensions allow choosing a
/// group of items, and the account part of the cost address allows choosing a
/// subaccount under 23, 91–94.
final costMappingInfoRegisters = <JsonMap>[
  {
    'code': 'cost_mapping',
    'label': 'Відповідність витрат класу 8',
    'orgScoped': true,
    'dims': [
      {
        'name': 'expenseItem',
        'label': 'Стаття витрат',
        'refType': 'expense_item',
        'choice': [
          {
            'param': r'$isGroup',
            'value': [true, false],
          },
        ],
      },
      {
        'name': 'division',
        'label': 'Підрозділ (центр витрат)',
        'refType': 'division',
      },
    ],
    'values': [
      {
        'name': 'expense',
        'label': 'Адреса витрат',
        'kind': 'COST_ADDRESS',
        'hint':
            'Рахунок без субрахунків під 23, 91, 92, 93 або 94 і аналітика, '
            'яку організація веде на ньому: куди закриття місяця списує '
            'витрати класу 8',
        'parts': [
          {
            'name': 'account',
            'label': 'Адреса витрат',
            'kind': 'ACCOUNT',
            'choice': [
              {'param': r'$leaf', 'value': true},
              {
                'param': r'$account',
                'value': ['23', '91', '92', '93', '94'],
              },
            ],
          },
        ],
      },
    ],
  },
];

/// The records of the rows as the server stores them: «Оренда офісу» → 92 from
/// January, moved to 93 from March; «Реклама» → 93 since January, ended from
/// 01.03; any item of «Магазин на Подолі» → 93.
List<JsonMap> sampleCostMappingRecords() => [
  {
    'expenseItem': rentItem,
    'expense': {'account': '92'},
    'validFrom': '2026-01-01',
  },
  {
    'expenseItem': rentItem,
    'expense': {
      'account': '93',
      'analytics': {projectType: pocketProject},
    },
    'validFrom': '2026-03-01',
  },
  {
    'expenseItem': adsItem,
    'expense': {'account': '93'},
    'validFrom': '2026-01-01',
  },
  {'expenseItem': adsItem, 'validFrom': '2026-03-01'},
  {
    'division': shopDivision,
    'expense': {'account': '93'},
    'validFrom': '2026-02-01',
  },
];

/// [standardRpc] with the catalogs, the accounts and the «Відповідність витрат
/// класу 8» register holding [records]. `costs.mapping.set` changes them as the
/// server does: the same key and date replace the record.
FakeRpc costMappingRpc({List<JsonMap>? records}) {
  final store = records ?? sampleCostMappingRecords();
  final rpc = standardRpc();
  final list = rpc.handlerOf('catalog.list')!;
  List<JsonMap> catalog(Object? type) => switch (type) {
    'expense_item' => _expenseItems,
    'division' => _divisions,
    'analytic_object' => _projects,
    _ => const [],
  };
  String key(JsonMap r) => '${r['expenseItem']}|${r['division']}';
  rpc
    ..onValue('meta.infoRegisters', costMappingInfoRegisters)
    ..on(
      'analytics.field.list',
      (p) => {
        'org': p['org'],
        'date': p['date'],
        'fields': costMappingAnalyticsFields,
      },
    )
    ..on('catalog.list', (p) {
      final items = catalog(p['type']);
      if (items.isEmpty) return list(p);
      final search = (p['search'] as String?)?.toLowerCase();
      return page([
        for (final i in items)
          if (search == null ||
              i['name'].toString().toLowerCase().contains(search))
            {...i, 'type': p['type']},
      ]);
    })
    ..on('catalog.get', (p) {
      final item = catalog(p['type']).where((i) => i['id'] == p['id']);
      if (item.isEmpty) {
        throw const RpcException(
          code: RpcErrorCode.notFound,
          message: 'Елемент не знайдено',
        );
      }
      return {...item.first, 'type': p['type'], 'data': <String, Object?>{}};
    })
    ..on('meta.accounts', (p) {
      final search = (p['search'] as String?) ?? '';
      return [
        for (final a in _accounts)
          if (a['code'].toString().startsWith(search) ||
              a['name'].toString().toLowerCase().contains(search.toLowerCase()))
            a,
      ];
    })
    ..on('costs.mapping.list', (p) {
      final date = p['date'] as String?;
      final sorted = [...store]
        ..sort((a, b) {
          final k = key(a).compareTo(key(b));
          return k != 0
              ? k
              : (a['validFrom']! as String).compareTo(
                  b['validFrom']! as String,
                );
        });
      if (date == null) {
        return {'org': p['org'], 'rows': sorted};
      }
      final latest = <String, JsonMap>{};
      for (final r in sorted) {
        if ((r['validFrom']! as String).compareTo(date) <= 0) {
          latest[key(r)] = r;
        }
      }
      return {
        'org': p['org'],
        'date': date,
        'rows': [
          for (final r in latest.values)
            if (r['expense'] != null) r,
        ],
      };
    })
    ..on('costs.mapping.set', (p) {
      final row = <String, Object?>{
        'expenseItem': ?p['expenseItem'],
        'division': ?p['division'],
        'expense': ?p['expense'],
        'validFrom': p['validFrom'],
      };
      store
        ..removeWhere(
          (r) => key(r) == key(row) && r['validFrom'] == row['validFrom'],
        )
        ..add(row);
      return row;
    });
  return rpc;
}
