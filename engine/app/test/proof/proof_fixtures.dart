// Proves «the backend says WHAT, the client says HOW» with a document type and
// a catalog type that no module of the program has: «Акт дегустації»
// (`tasting_act`) and «Сорт» (`variety`). Each test changes only this data in
// the fake server; the client code stays as it is. All data is made up.
import 'package:oblik/core/json.dart';

import '../support/fake_rpc.dart';
import '../support/fixtures.dart';

const tastingType = 'tasting_act';
const varietyType = 'variety';

const actId = '0192f000-0000-7000-8000-00000000d0a1';
const merlotId = '0192f000-0000-7000-8000-00000000d0b1';
const rieslingId = '0192f000-0000-7000-8000-00000000d0b2';
const sapereviId = '0192f000-0000-7000-8000-00000000d0b3';

/// The command of the «Акт дегустації» module: rates every sample by the
/// panel's marks (a made-up method of a made-up module).
const rateAll = 'tasting.rateAll';

/// One field of the model.
JsonMap fieldOf(
  String name,
  String label,
  String kind, {
  bool required = false,
  String? facet,
  bool summary = false,
  bool computed = false,
  bool readOnly = false,
  String? hint,
  String? refType,
  List<JsonMap>? enumValues,
}) => {
  'name': name,
  'label': label,
  'kind': kind,
  if (required) 'required': true,
  'facet': ?facet,
  if (summary) 'summary': true,
  if (computed) 'computed': true,
  if (readOnly) 'readOnly': true,
  'hint': ?hint,
  'refType': ?refType,
  'enumValues': ?enumValues,
};

const verdicts = <JsonMap>[
  {'value': 'EXCELLENT', 'label': 'Відмінно'},
  {'value': 'GOOD', 'label': 'Добре'},
  {'value': 'POOR', 'label': 'Незадовільно'},
];

const colors = <JsonMap>[
  {'value': 'RED', 'label': 'Червоне'},
  {'value': 'WHITE', 'label': 'Біле'},
  {'value': 'ROSE', 'label': 'Рожеве'},
];

const criteria = <JsonMap>[
  {'value': 'AROMA', 'label': 'Аромат'},
  {'value': 'TASTE', 'label': 'Смак'},
];

/// The act header: a field of every kind in the model.
List<JsonMap> tastingHeader() => [
  fieldOf('variety', 'Сорт', 'REF', refType: varietyType, required: true),
  fieldOf('tastedOn', 'Дата дегустації', 'DATE'),
  fieldOf('harvest', 'Урожай', 'PERIOD'),
  fieldOf('taster', 'Дегустатор', 'STRING'),
  fieldOf('impression', 'Враження', 'TEXT'),
  fieldOf('samples', 'Кількість зразків', 'INT'),
  fieldOf('acidity', 'Кислотність', 'DECIMAL'),
  fieldOf('fee', 'Вартість дегустації', 'AMOUNT'),
  fieldOf('volume', 'Обʼєм', 'QTY'),
  fieldOf('bottlePrice', 'Ціна пляшки', 'PRICE'),
  fieldOf('rate', 'Курс', 'RATE'),
  fieldOf('blind', 'Наосліп', 'BOOL'),
  fieldOf('verdict', 'Оцінка', 'ENUM', enumValues: verdicts),
  fieldOf('account', 'Рахунок витрат', 'ACCOUNT'),
];

/// The panel's marks: a sort × a criterion → a score.
JsonMap marksTable({JsonMap? shape}) => {
  'name': 'marks',
  'label': 'Оцінки комісії',
  'fields': [
    fieldOf('variety', 'Сорт', 'REF', refType: varietyType, required: true),
    fieldOf('criterion', 'Критерій', 'ENUM', enumValues: criteria),
    fieldOf('score', 'Бал', 'INT'),
  ],
  'shape': ?shape,
};

/// The tasting costs.
JsonMap costsTable() => {
  'name': 'costs',
  'label': 'Витрати',
  'fields': [
    fieldOf('item', 'Стаття', 'STRING', required: true),
    fieldOf('amount', 'Сума', 'AMOUNT', required: true),
  ],
};

/// The type's standard commands and the module's own, as the server describes
/// them (`actions`, backend `platform/meta/actions.rs`).
List<JsonMap> tastingActions({List<JsonMap> extra = const []}) => [
  ...extra,
  {
    'id': 'edit',
    'label': 'Записати',
    'method': 'doc.save',
    'scope': 'ITEM',
    'standard': 'EDIT',
  },
  {
    'id': 'post',
    'label': 'Провести',
    'method': 'doc.post',
    'scope': 'ITEM',
    'standard': 'POST',
  },
];

/// The metadata of «Акт дегустації»; [header] and [tables] replace the
/// parts a test changes.
JsonMap tastingMeta({
  List<JsonMap>? header,
  List<JsonMap>? tables,
  List<JsonMap>? actions,
}) => {
  'code': tastingType,
  'label': 'Акт дегустації',
  'labelPlural': 'Акти дегустації',
  'module': 'tasting',
  'fields': header ?? tastingHeader(),
  'tables': tables ?? [marksTable(), costsTable()],
  'basedOn': <String>[],
  'postable': true,
  'actions': actions ?? tastingActions(),
};

/// The act as `doc.get` returns it.
JsonMap tastingAct({
  JsonMap header = const {},
  JsonMap fieldStates = const {},
  List<JsonMap>? availableActions,
  List<JsonMap>? marks,
}) => {
  'id': actId,
  'type': tastingType,
  'org': orgId,
  'number': 'АД-000007',
  'date': '2026-03-15',
  'seq': 7,
  'status': 'DRAFT',
  'deletionMark': false,
  'version': 2,
  'typeLabel': 'Акт дегустації',
  r'org$': 'ТОВ «Приклад Трейд»',
  'basedOn': null,
  'comment': '',
  'header': {
    'variety': merlotId,
    r'variety$': 'Мерло',
    'tastedOn': '2026-03-14',
    'harvest': '2025-09',
    'taster': 'Ірина Дегустаторенко',
    'impression': 'Ягідний букет',
    'samples': 6,
    'acidity': '5.8',
    'fee': '1440.00',
    'volume': '4.500',
    'bottlePrice': '320.5000',
    'rate': '41.2500',
    'blind': true,
    'verdict': 'GOOD',
    'account': '949',
    ...header,
  },
  'tables': {
    'marks':
        marks ??
        [
          {
            'variety': merlotId,
            r'variety$': 'Мерло',
            'criterion': 'AROMA',
            'score': 8,
          },
          {
            'variety': merlotId,
            r'variety$': 'Мерло',
            'criterion': 'TASTE',
            'score': 9,
          },
          {
            'variety': rieslingId,
            r'variety$': 'Рислінг',
            'criterion': 'AROMA',
            'score': 7,
          },
        ],
    'costs': [
      {'item': 'Келихи', 'amount': '400.00'},
      {'item': 'Сир', 'amount': '1040.00'},
    ],
  },
  'totals': <String, Object?>{},
  'fieldStates': fieldStates,
  'availableActions': ?availableActions,
};

/// «Сорт»: [fields] replace the attributes a test changes.
JsonMap varietyMeta({List<JsonMap>? fields}) => {
  'code': varietyType,
  'label': 'Сорт',
  'labelPlural': 'Сорти',
  'hierarchical': false,
  'orgScoped': false,
  'fields':
      fields ??
      [
        fieldOf('color', 'Колір', 'ENUM', enumValues: colors),
        fieldOf('region', 'Регіон', 'STRING'),
        fieldOf('harvestYear', 'Рік урожаю', 'INT'),
      ],
  'searchBy': ['code', 'name'],
};

final varieties = <JsonMap>[
  {
    'id': merlotId,
    'code': 'С-01',
    'name': 'Мерло',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'color': 'RED', 'region': 'Одеська', 'harvestYear': 2025},
  },
  {
    'id': rieslingId,
    'code': 'С-02',
    'name': 'Рислінг',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'color': 'WHITE', 'region': 'Закарпатська', 'harvestYear': 2024},
  },
  {
    'id': sapereviId,
    'code': 'С-03',
    'name': 'Сапераві',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'color': 'RED', 'region': 'Херсонська', 'harvestYear': 2025},
  },
];

/// The fake server of the proof: the standard metadata plus the two
/// made-up types, `doc.get` of the act, `catalog.list` of the sorts, a
/// recalculation that returns the document as it came.
FakeRpc proofRpc({JsonMap? meta, JsonMap? catalog, JsonMap? act}) {
  final rpc = standardRpc()
    ..onValue('meta.documentTypes', [...documentTypes, meta ?? tastingMeta()])
    ..onValue('meta.catalogTypes', [...catalogTypes, catalog ?? varietyMeta()])
    ..onValue('doc.get', act ?? tastingAct())
    ..onValue('doc.movements.get', {
      'gl': <Object?>[],
      'registers': <Object?>[],
    })
    ..onValue('choice.links.calculate', {
      'changes': <Object?>[],
      'notices': <Object?>[],
    })
    ..on('doc.recalculate', (p) => asJsonMap(p['doc']));
  final list = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] != varietyType) return list(p);
    final search = (p['search'] as String?)?.toLowerCase();
    return page([
      for (final v in varieties)
        if (search == null ||
            v['name'].toString().toLowerCase().contains(search))
          v,
    ]);
  });
  rpc.on('catalog.get', (p) => varieties.firstWhere((v) => v['id'] == p['id']));
  return rpc;
}
