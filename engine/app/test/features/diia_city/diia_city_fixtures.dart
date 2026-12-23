// Server answers of the Дія Сіті methods for the tests of the feature: the
// register `diia_city_status` as `meta.infoRegisters` describes it and the
// records of scenario `engine-core/diia-city-status`.
import 'package:oblik/core/json.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';

const diiaOrgId = '0192f000-0000-7000-8000-00000000d1a0';

/// `meta.infoRegisters` with `diia_city_status` (engine `diia_city.rs`).
final diiaInfoRegisters = <JsonMap>[
  {
    'code': 'diia_city_status',
    'label': 'Статус резидента Дія Сіті',
    'orgScoped': true,
    'dims': <Object?>[],
    'values': [
      {'name': 'resident', 'label': 'Резидент Дія Сіті', 'kind': 'BOOL'},
      {
        'name': 'statusDate',
        'label': 'Дата внесення до реєстру резидентів Дія Сіті',
        'kind': 'DATE',
      },
      {
        'name': 'profitRegime',
        'label': 'Режим оподаткування прибутку',
        'kind': 'ENUM',
        'enumValues': [
          {
            'value': 'GENERAL',
            'label': 'Загальні умови: податок з фінансового результату (ст. 134 ПКУ)',
          },
          {
            'value': 'SPECIAL',
            'label':
                'Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)',
          },
        ],
      },
      {
        'name': 'qualifiedIncomeOk',
        'label': 'Частку кваліфікованих доходів дотримано',
        'kind': 'BOOL',
      },
      {
        'name': 'startup',
        'label':
            'Статус набуто за ч. 3 ст. 5 Закону № 1667-IX (перехідний '
            'період щодо 9 спеціалістів)',
        'kind': 'BOOL',
      },
      {
        'name': 'defenceCity',
        'label':
            'Одночасно резидент Дефенс Сіті (без пільг ПДФО і ЄСВ, Закон '
            '№ 4577-IX)',
        'kind': 'BOOL',
      },
    ],
  },
];

/// Resident from 14.03.2025 on the general conditions, special from
/// 01.01.2026.
final diiaHistory = <JsonMap>[
  {
    'validFrom': '2025-03-14',
    'resident': true,
    'statusDate': '2025-03-14',
    'profitRegime': 'GENERAL',
    'qualifiedIncomeOk': true,
  },
  {
    'validFrom': '2026-01-01',
    'resident': true,
    'statusDate': '2025-03-14',
    'profitRegime': 'SPECIAL',
    'qualifiedIncomeOk': true,
  },
];

/// A server with the register, a history (empty by default) and
/// `org.diiaCityStatus.set` that appends the record to the history.
FakeRpc diiaRpc({List<JsonMap>? history}) {
  final records = [...?history];
  final rpc = standardRpc()
    ..onValue('meta.infoRegisters', diiaInfoRegisters)
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on('org.diiaCityStatus.list', (_) => records);
  rpc.on('org.diiaCityStatus.set', (p) {
    final record = {...p}..remove('org');
    records
      ..removeWhere((r) => r['validFrom'] == record['validFrom'])
      ..add(record)
      ..sort((a, b) => '${a['validFrom']}'.compareTo('${b['validFrom']}'));
    return record;
  });
  return rpc;
}
