// Choice-parameter fixtures: JSON shaped like the server's `meta.documentTypes`
// / `catalog.list {choice}` / `choice.links.calculate` /
// `doc.basedOnOption.list`. Other packages may use them in their FakeRpc tests.
import 'package:oblik/core/json.dart';

import 'fake_rpc.dart';
import 'fixtures.dart';

const officeId = '0192f000-0000-7000-8000-0000000000f1';
const sweetId = '0192f000-0000-7000-8000-0000000000f2';
const contractOfficePurchaseId = '0192f000-0000-7000-8000-000000000101';
const contractOfficeSaleId = '0192f000-0000-7000-8000-000000000102';
const contractSweetPurchaseId = '0192f000-0000-7000-8000-000000000103';
const contractOtherOrgId = '0192f000-0000-7000-8000-000000000104';
const divisionMainId = '0192f000-0000-7000-8000-000000000201';
const divisionOtherOrgId = '0192f000-0000-7000-8000-000000000202';

/// The supplier counterparties of the choice scenarios.
final choiceCounterparties = <JsonMap>[
  {
    'id': officeId,
    'code': 'К-010',
    'name': 'ТОВ «Офіс-Центр»',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'edrpou': '30000010', 'kind': 'LEGAL'},
  },
  {
    'id': sweetId,
    'code': 'К-011',
    'name': 'ТОВ «Солодкий світ»',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'edrpou': '30000011', 'kind': 'LEGAL'},
  },
];

JsonMap _contract(
  String id,
  String code,
  String name,
  String org,
  String cp,
  String cpName,
  String kind,
) => {
  'id': id,
  'code': code,
  'name': name,
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'data': {
    'org': org,
    r'org$': org == orgId ? 'ТОВ «Приклад Трейд»' : 'ФОП Петренко',
    'counterparty': cp,
    r'counterparty$': cpName,
    'kind': kind,
  },
};

final contracts = <JsonMap>[
  _contract(
    contractOfficePurchaseId,
    'Д-001',
    'Договір поставки № 1',
    orgId,
    officeId,
    'ТОВ «Офіс-Центр»',
    'PURCHASE',
  ),
  _contract(
    contractOfficeSaleId,
    'Д-002',
    'Договір продажу № 2',
    orgId,
    officeId,
    'ТОВ «Офіс-Центр»',
    'SALE',
  ),
  _contract(
    contractSweetPurchaseId,
    'Д-003',
    'Договір поставки № 3',
    orgId,
    sweetId,
    'ТОВ «Солодкий світ»',
    'PURCHASE',
  ),
  _contract(
    contractOtherOrgId,
    'Д-004',
    'Договір поставки № 4',
    org2Id,
    officeId,
    'ТОВ «Офіс-Центр»',
    'PURCHASE',
  ),
];

final contractType = <String, Object?>{
  'code': 'contract',
  'label': 'Договір',
  'labelPlural': 'Договори',
  'hierarchical': false,
  'orgScoped': true,
  'fields': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
      'required': true,
    },
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
      'required': true,
      'summary': true,
      'choice': [
        {'param': r'$isGroup', 'value': false, 'implicit': true},
      ],
    },
    {
      'name': 'kind',
      'label': 'Вид',
      'kind': 'ENUM',
      'required': true,
      'summary': true,
      'enumValues': [
        {'value': 'SALE', 'label': 'З покупцем'},
        {'value': 'PURCHASE', 'label': 'З постачальником'},
        {'value': 'OTHER', 'label': 'Інший'},
      ],
    },
    {
      'name': 'note',
      'label': 'Примітка',
      'kind': 'STRING',
      'visibleWhen': {
        'field': 'kind',
        'in': ['OTHER'],
      },
    },
    {'name': 'service', 'label': 'Службове', 'kind': 'STRING', 'hidden': true},
  ],
};

final divisionType = <String, Object?>{
  'code': 'division',
  'label': 'Підрозділ',
  'labelPlural': 'Підрозділи',
  'hierarchical': false,
  'orgScoped': true,
  'fields': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
      'required': true,
    },
  ],
};

final divisions = <JsonMap>[
  {
    'id': divisionMainId,
    'code': 'П-01',
    'name': 'Основний цех',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'org': orgId},
  },
  {
    'id': divisionOtherOrgId,
    'code': 'П-02',
    'name': 'Цех ФОП',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'org': org2Id},
  },
];

/// `purchase_receipt.contract` as `meta.documentTypes` publishes it.
final purchaseContractField = <String, Object?>{
  'name': 'contract',
  'label': 'Договір',
  'kind': 'REF',
  'refType': 'contract',
  'required': true,
  'choice': [
    {'param': r'$org', 'context': 'ORG', 'implicit': true},
    {'param': 'counterparty', 'field': 'counterparty'},
    {
      'param': 'kind',
      'value': ['PURCHASE', 'OTHER'],
      'message':
          'Договір має бути з постачальником (вид «З постачальником» '
          'або «Інший»). Оберіть договір закупівлі.',
    },
  ],
  'autoFill': true,
};

final purchaseReceiptMeta = <String, Object?>{
  'code': 'trade.purchase_receipt',
  'label': 'Надходження товарів і послуг',
  'labelPlural': 'Надходження товарів і послуг',
  'module': 'trade',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Постачальник',
      'kind': 'REF',
      'refType': 'counterparty',
      'required': true,
      'fillFrom': [
        {'field': 'contract', 'attr': 'counterparty'},
      ],
    },
    purchaseContractField,
  ],
  'tables': <JsonMap>[],
  'basedOn': <String>[],
  'postable': true,
};

/// The chips the server answers for `purchase_receipt.contract` with the
/// supplier [cpName] chosen.
List<JsonMap> contractApplied(String? cpName) => [
  {
    'param': r'$org',
    'label': 'Організація',
    'value': 'ТОВ «Приклад Трейд»',
    'strict': true,
  },
  if (cpName != null)
    {
      'param': 'counterparty',
      'label': 'Контрагент',
      'value': cpName,
      'strict': true,
    },
  {
    'param': 'kind',
    'label': 'Вид',
    'value': ['З постачальником', 'Інший'],
    'strict': true,
  },
];

/// Emulates the server's `catalog.list` for contracts with `choice` of
/// `purchase_receipt.contract`: organization, the counterparty from the
/// form values and the purchase kinds. Other types come from [fallback].
RpcHandler contractChoiceList(RpcHandler fallback) => (p) {
  if (p['type'] != 'contract') return fallback(p);
  final choice = p['choice'] is Map ? asJsonMap(p['choice']) : null;
  final org = (choice?['org'] ?? p['org'])?.toString();
  final values = choice == null
      ? const <String, Object?>{}
      : asJsonMap(choice['values']);
  final cp = values['counterparty']?.toString();
  final cpName = values[r'counterparty$']?.toString();
  final rows = [
    for (final c in contracts)
      if (org == null || asJsonMap(c['data'])['org'] == org)
        if (choice == null ||
            ((cp == null || asJsonMap(c['data'])['counterparty'] == cp) &&
                const [
                  'PURCHASE',
                  'OTHER',
                ].contains(asJsonMap(c['data'])['kind'])))
          c,
  ];
  return {
    'items': rows,
    'total': rows.length,
    if (choice != null) 'applied': contractApplied(cp == null ? null : cpName),
    'relaxed': false,
  };
};

/// `doc.basedOnOption.list` of a purchase receipt from a resident supplier.
final basedOnOptionsResident = <JsonMap>[
  {
    'type': 'vat.incoming_tax_invoice',
    'label': 'Вхідна податкова накладна',
    'available': true,
    'needsPost': false,
    'unique': true,
    'hint':
        'Повторна реєстрація тієї самої податкової накладної постачальника '
        'подвоїть податковий кредит (п. 198.6 ПКУ).',
  },
  {
    'type': 'vat.tax_invoice',
    'label': 'Податкова накладна',
    'available': false,
    'reason': 'Податкову накладну на це надходження складає постачальник.',
    'needsPost': false,
    'alternative': 'vat.incoming_tax_invoice',
    'alternativeLabel': 'Вхідна податкова накладна',
    'unique': true,
    'hint':
        'Друга податкова накладна на ту саму подію подвоїть податкові '
        "зобов'язання (п. 201.1 ПКУ). Щоб змінити суми, складіть "
        'розрахунок коригування до наявної.',
    'alternativeUnique': true,
  },
];
