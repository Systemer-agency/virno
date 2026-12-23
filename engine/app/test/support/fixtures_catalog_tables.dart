// Catalog types with table parts (`CatalogTypeMeta.tables`), shaped as
// `meta.catalogTypes` returns them: a production BOM (mod-production
// `bom.rs`), a person with the HR extension tables (mod-payroll
// `person_ext.rs`) and a fixed asset with its read-only history.
import 'package:oblik/core/json.dart';

import 'fixtures.dart';

const bomId = '0192f000-0000-7000-8000-0000000000f1';
const personId = '0192f000-0000-7000-8000-0000000000f2';
const flourId = '0192f000-0000-7000-8000-0000000000f3';
const sugarId = '0192f000-0000-7000-8000-0000000000f4';
const breadId = '0192f000-0000-7000-8000-0000000000f5';

final bomType = <String, Object?>{
  'code': 'production.bom',
  'label': 'Специфікація (норми витрат)',
  'labelPlural': 'Специфікації',
  'quick': ['code', 'name', 'org', 'product', 'qtyBase'],
  'orgScoped': true,
  'module': 'production',
  'fields': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
      'required': true,
    },
    {
      'name': 'product',
      'label': 'Продукт',
      'kind': 'REF',
      'refType': 'item',
      'required': true,
    },
    {
      'name': 'qtyBase',
      'label': 'На кількість продукту',
      'kind': 'QTY',
      'required': true,
      'default': '1',
    },
    {
      'name': 'withWaste',
      'label': 'Є зворотні відходи',
      'kind': 'BOOL',
      'default': false,
    },
  ],
  'tables': [
    {
      'name': 'materials',
      'label': 'Матеріали',
      'fields': [
        {
          'name': 'item',
          'label': 'Матеріал',
          'kind': 'REF',
          'refType': 'item',
          'required': true,
          'choice': [
            {'param': r'$isGroup', 'value': false},
          ],
        },
        {'name': 'qty', 'label': 'Норма', 'kind': 'QTY', 'required': true},
        {
          'name': 'service',
          'label': 'Службове',
          'kind': 'STRING',
          'hidden': true,
        },
        {
          'name': 'wasteNote',
          'label': 'Примітка про відходи',
          'kind': 'STRING',
          'visibleWhen': {
            'field': 'withWaste',
            'in': [true],
          },
        },
      ],
    },
    {
      'name': 'waste',
      'label': 'Зворотні відходи',
      'fields': [
        {
          'name': 'item',
          'label': 'Відходи',
          'kind': 'REF',
          'refType': 'item',
          'required': true,
        },
        {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY', 'required': true},
      ],
    },
  ],
};

final personType = <String, Object?>{
  'code': 'person',
  'label': 'Фізична особа',
  'labelPlural': 'Фізичні особи',
  'quick': ['code', 'name', 'lastName'],
  'fields': [
    {
      'name': 'lastName',
      'label': 'Прізвище',
      'kind': 'STRING',
      'required': true,
    },
  ],
  'tables': [
    {
      'name': 'children',
      'label': 'Діти',
      'fields': [
        {
          'name': 'name',
          'label': "Прізвище, ім'я, по батькові",
          'kind': 'STRING',
          'required': true,
        },
        {
          'name': 'birthDate',
          'label': 'Дата народження',
          'kind': 'DATE',
          'required': true,
        },
        {'name': 'disabled', 'label': 'Дитина з інвалідністю', 'kind': 'BOOL'},
      ],
    },
    {
      'name': 'education',
      'label': 'Освіта',
      'fields': [
        {
          'name': 'level',
          'label': 'Рівень освіти',
          'kind': 'ENUM',
          'required': true,
          'enumValues': [
            {'value': 'COMPLETE_SECONDARY', 'label': 'Повна загальна середня'},
            {'value': 'BACHELOR', 'label': 'Бакалавр'},
            {'value': 'MASTER', 'label': 'Магістр'},
          ],
        },
        {'name': 'institution', 'label': 'Заклад освіти', 'kind': 'STRING'},
        {'name': 'year', 'label': 'Рік закінчення', 'kind': 'INT'},
      ],
    },
  ],
};

/// A table with every column filled by the server (the history of the
/// depreciation parameters of a fixed asset).
final historyType = <String, Object?>{
  'code': 'tool',
  'label': 'Інструмент',
  'labelPlural': 'Інструменти',
  'quick': ['code', 'name'],
  'fields': <JsonMap>[],
  'tables': [
    {
      'name': 'estimateHistory',
      'label': 'Зміни параметрів',
      'fields': [
        {
          'name': 'validFrom',
          'label': 'Діє з місяця',
          'kind': 'DATE',
          'readOnly': true,
        },
        {
          'name': 'usefulLife',
          'label': 'Строк, міс.',
          'kind': 'INT',
          'readOnly': true,
        },
      ],
    },
  ],
};

final materials = <JsonMap>[
  {
    'id': flourId,
    'code': 'М-001',
    'name': 'Борошно пшеничне',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'kind': 'MATERIAL'},
  },
  {
    'id': sugarId,
    'code': 'М-002',
    'name': 'Цукор',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'kind': 'MATERIAL'},
  },
  {
    'id': breadId,
    'code': 'П-001',
    'name': 'Хліб білий',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'kind': 'PRODUCT'},
  },
];

JsonMap bomJson({List<JsonMap>? rows}) => {
  'id': bomId,
  'type': 'production.bom',
  'code': 'СП-001',
  'name': 'Хліб білий',
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'version': 1,
  'data': {
    'org': orgId,
    r'org$': 'ТОВ «Тест»',
    'product': breadId,
    r'product$': 'Хліб білий',
    'qtyBase': '1.000',
    'withWaste': false,
    'materials':
        rows ??
        [
          {'item': flourId, r'item$': 'Борошно пшеничне', 'qty': '0.650'},
        ],
  },
};

JsonMap personJson() => {
  'id': personId,
  'type': 'person',
  'code': 'ФО-001',
  'name': 'Коваль Анна',
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'version': 1,
  'data': {'lastName': 'Коваль'},
};
