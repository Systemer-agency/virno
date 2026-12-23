// JSON fixtures of the HR screens, shaped like the responses of a live
// `ledgerd` for the demo database. Names, numbers and codes are made up.
import 'package:oblik/core/json.dart';

import 'fake_rpc.dart';
import 'fixtures.dart';

const hrEmp1 = '0192f000-0000-7000-8000-000000000601';
const hrEmp2 = '0192f000-0000-7000-8000-000000000602';
const hrPerson1 = '0192f000-0000-7000-8000-000000000611';
const hrDivision = '0192f000-0000-7000-8000-000000000621';
const hrPosAccountant = '0192f000-0000-7000-8000-000000000631';
const hrPosManager = '0192f000-0000-7000-8000-000000000632';
const hrScheduleDoc = '0192f000-0000-7000-8000-000000000641';
const hrTck = '0192f000-0000-7000-8000-000000000661';

final hrEmployees = <JsonMap>[
  {
    'id': hrEmp1,
    'code': '0001',
    'name': 'Коваленко Ірина Петрівна',
    'employed': true,
    'hireDate': '2020-09-01',
    'dismissalDate': null,
    'salary': '20000.00',
    r'position$': 'Бухгалтер',
  },
  {
    'id': hrEmp2,
    'code': '0002',
    'name': 'Шевчук Олег Іванович',
    'employed': true,
    'hireDate': '2024-02-01',
    'dismissalDate': null,
    'salary': '10000.00',
    r'position$': 'Менеджер',
  },
  {
    'id': '0192f000-0000-7000-8000-000000000603',
    'code': '0003',
    'name': 'Звільнений Петро Петрович',
    'employed': false,
    'hireDate': '2021-05-01',
    'dismissalDate': '2026-02-15',
    r'position$': 'Водій',
  },
];

/// `hr.staffing.get` on 01.11.2026: Бухгалтер has 1,5 units (one occupied, 0,5
/// vacant); Менеджер has 1 unit occupied at 0,5 rate by a part-timer.
JsonMap vacancies() => {
  'schedule': {
    'doc': hrScheduleDoc,
    'number': 'ШР-000001',
    'effectiveDate': '2026-11-01',
  },
  'rows': [
    {
      'division': hrDivision,
      r'division$': 'Бухгалтерія',
      'position': hrPosAccountant,
      r'position$': 'Бухгалтер',
      'classifierCode': '3433',
      'units': '1.5',
      'salary': '18000.00',
      'monthlyFund': '27000.00',
      'occupied': '1',
      'temporarilyAbsent': '0',
      'vacant': '0.5',
      'outside': false,
      'employees': [
        {
          'employee': hrEmp1,
          'name': 'Коваленко Ірина Петрівна',
          'tabNumber': '0001',
          'rate': '1',
          'salary': '18000.00',
          'employment': 'MAIN',
          'since': '2020-09-01',
          'absent': false,
          'replaced': false,
        },
      ],
    },
    {
      'division': hrDivision,
      r'division$': 'Бухгалтерія',
      'position': hrPosManager,
      r'position$': 'Менеджер',
      'classifierCode': '1475.4',
      'units': '1',
      'salary': '20000.00',
      'monthlyFund': '20000.00',
      'occupied': '1',
      'temporarilyAbsent': '0',
      'vacant': '0',
      'outside': false,
      'employees': [
        {
          'employee': hrEmp2,
          'name': 'Шевчук Олег Іванович',
          'tabNumber': '0002',
          'rate': '1',
          'salary': '20000.00',
          'employment': 'MAIN',
          'since': '2024-02-01',
          'absent': false,
          'replaced': false,
        },
      ],
    },
  ],
  'totals': {
    'units': '2.5',
    'occupied': '2',
    'temporarilyAbsent': '0',
    'vacant': '0.5',
    'monthlyFund': '47000.00',
  },
};

final hrDivisions = <JsonMap>[
  {
    'id': hrDivision,
    'code': '01',
    'name': 'Бухгалтерія',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'org': orgId},
  },
];

final hrPositions = <JsonMap>[
  {
    'id': hrPosAccountant,
    'code': '001',
    'name': 'Бухгалтер',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'classifierCode': '3433'},
  },
  {
    'id': hrPosManager,
    'code': '002',
    'name': 'Менеджер',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'classifierCode': '1475.4'},
  },
];

JsonMap personalCard() => {
  'employee': {
    'id': hrEmp1,
    'name': 'Коваленко Ірина Петрівна',
    'tabNumber': '0001',
    'rnokpp': '3000000001',
    'employment': 'main',
    r'employment$': 'Основне місце роботи',
    'hireDate': '2020-09-01',
    'dismissalDate': null,
    'contractKind': 'INDEFINITE',
    r'contractKind$': 'Безстроковий',
    'contractEnd': null,
    'probationEnd': null,
    'person': hrPerson1,
  },
  'person': {
    'name': 'Коваленко Ірина Петрівна',
    'birthDate': '1990-04-12',
    'military': [
      {
        'from': '2026-01-10',
        'category': 'LIABLE',
        'rank': 'солдат',
        'vos': '100500',
        'vodDate': '2026-01-10',
        'tck': hrTck,
        r'tck$': 'Печерський РТЦК та СП',
      },
    ],
  },
  'terms': {
    'division': hrDivision,
    r'division$': 'Бухгалтерія',
    'position': hrPosAccountant,
    r'position$': 'Бухгалтер',
    'salary': '20000.00',
    'rate': '1',
    'schedule': null,
  },
  'history': [
    {
      'doc': '0192f000-0000-7000-8000-000000000671',
      'docType': 'hr.hire',
      'number': 'ПР-000001',
      'date': '2020-09-01',
      'effectiveDate': '2020-09-01',
      'employee': hrEmp1,
      r'employee$': 'Коваленко Ірина Петрівна',
      'event': 'HIRE',
      r'event$': 'Прийняття',
      'summary': 'Прийняття на роботу; Оклад: — → 20 000,00',
      'changes': <Object?>[],
    },
  ],
  'vacations': {
    'employee': hrEmp1,
    'date': '2026-03-20',
    'workYears': [
      {
        'from': '2025-09-01',
        'to': '2026-08-31',
        'excluded': 0,
        'counted': 201,
        'kinds': [
          {
            'kind': 'ANNUAL',
            'kindLabel': 'Щорічна основна',
            'entitled': '24',
            'accrued': '13',
            'opening': '0',
            'used': '0',
            'compensated': '0',
            'balance': '13',
            'deferredMartial': '0',
          },
        ],
      },
    ],
    'totals': [
      {
        'kind': 'ANNUAL',
        'kindLabel': 'Щорічна основна',
        'balance': '13',
        'deferredMartial': '0',
        'advance': '0',
      },
    ],
  },
  'absences': [
    {
      'doc': '0192f000-0000-7000-8000-000000000681',
      'number': 'ВД-000001',
      'kind': 'відпустка',
      'from': '2026-02-02',
      'to': '2026-02-15',
    },
  ],
  'military': {
    'from': '2026-01-10',
    'category': 'LIABLE',
    'rank': 'солдат',
    'vos': '100500',
  },
  'tenure': {
    'insurance': {'years': 12, 'months': 3, 'days': 5},
    'general': {'years': 12, 'months': 3, 'days': 5},
    'ours': {'years': 5, 'months': 6, 'days': 19},
    'sickPercent': '100',
    'periods': <Object?>[],
  },
  'deadlines': <Object?>[],
};

/// The `meta.catalogTypes` entry of the person catalog with the HR tables.
final personCatalogType = <String, Object?>{
  'code': 'person',
  'label': 'Фізична особа',
  'labelPlural': 'Фізичні особи',
  'hierarchical': false,
  'orgScoped': false,
  'fields': <Object?>[],
  'tables': [
    {
      'name': 'military',
      'label': 'Військовий облік',
      'fields': [
        {'name': 'from', 'label': 'Діє з', 'kind': 'DATE', 'required': true},
        {
          'name': 'category',
          'label': 'Категорія обліку',
          'kind': 'ENUM',
          'required': true,
          'enumValues': [
            {'value': 'CONSCRIPT', 'label': 'Призовник'},
            {'value': 'LIABLE', 'label': "Військовозобов'язаний"},
          ],
        },
        {'name': 'rank', 'label': 'Військове звання', 'kind': 'STRING'},
        {'name': 'vos', 'label': 'ВОС', 'kind': 'STRING'},
      ],
    },
    {
      'name': 'tenure',
      'label': 'Стаж до прийняття',
      'fields': [
        {'name': 'from', 'label': 'З', 'kind': 'DATE', 'required': true},
        {'name': 'to', 'label': 'По', 'kind': 'DATE', 'required': true},
      ],
    },
  ],
};

const _hrSavedId = '0192f000-0000-7000-8000-000000000651';

/// A new draft of the type in the `doc.new` params [p], as the server returns
/// it.
JsonMap _newHrDoc(JsonMap p) => {
  'id': draftId,
  'type': p['type'],
  'org': p['org'] ?? orgId,
  'number': '',
  'date': p['date'] ?? '2026-11-30',
  'status': 'DRAFT',
  'deletionMark': false,
  'version': 0,
  'header': <String, Object?>{},
  'tables': <String, Object?>{},
};

/// [standardRpc] with the HR methods and catalogs.
FakeRpc hrRpc() {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [...catalogTypes, personCatalogType])
    ..onValue('payroll.employee.list', hrEmployees)
    ..onValue('hr.staffing.get', vacancies())
    ..onValue('hr.personalCard.get', personalCard())
    ..onValue('hr.event.list', personalCard()['history'])
    ..on('doc.list', (_) => page(const []))
    ..on('doc.new', (p) => _newHrDoc(p))
    ..on('doc.recalculate', (p) => asJsonMap(p['doc']))
    ..on('doc.save', (p) {
      final doc = asJsonMap(p['doc']);
      return {
        ...doc,
        'id': _hrSavedId,
        'number': 'ДОК-000001',
        'status': p['post'] == true ? 'POSTED' : 'DRAFT',
        'version': 1,
      };
    });
  final list = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    return switch (p['type']) {
      'division' => page(hrDivisions),
      'position' => page(hrPositions),
      _ => list(p),
    };
  });
  return rpc;
}
