// JSON fixtures shaped exactly like the answers of the server.
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/decimal_arithmetic.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';

import 'fake_rpc.dart';
import 'fixtures_sections.dart';

const orgId = '0192f000-0000-7000-8000-000000000001';
const org2Id = '0192f000-0000-7000-8000-000000000002';
const alphaId = '0192f000-0000-7000-8000-0000000000a1';
const betaId = '0192f000-0000-7000-8000-0000000000b1';
const itemChairId = '0192f000-0000-7000-8000-0000000000c1';
const itemTableId = '0192f000-0000-7000-8000-0000000000c2';
const warehouseId = '0192f000-0000-7000-8000-0000000000d1';
const invoiceId = '0192f000-0000-7000-8000-0000000000e1';
const paymentId = '0192f000-0000-7000-8000-0000000000e2';

/// Id that `doc.new` / `doc.copy` assign to an unsaved draft (version 0).
const draftId = '0192f000-0000-7000-8000-0000000000e9';

final organizations = <JsonMap>[
  {
    'id': orgId,
    'code': '0001',
    'name': 'ТОВ «Приклад Трейд»',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'edrpou': '12345678', 'vatPayer': true},
  },
  {
    'id': org2Id,
    'code': '0002',
    'name': 'ФОП Петренко',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'edrpou': '1234567890', 'vatPayer': false},
  },
];

final counterparties = <JsonMap>[
  {
    'id': alphaId,
    'code': 'К-001',
    'name': 'ТОВ «Альфа»',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {
      'edrpou': '30000001',
      'kind': 'LEGAL',
      'vatPayer': true,
      'iban': 'UA213223130000026007233566001',
    },
  },
  {
    'id': betaId,
    'code': 'К-002',
    'name': 'ТОВ «Бета»',
    'isGroup': false,
    'parent': null,
    'deletionMark': true,
    'data': {'edrpou': '30000002', 'kind': 'FOP', 'vatPayer': false},
  },
];

final items = <JsonMap>[
  {
    'id': itemChairId,
    'code': 'Т-001',
    'name': 'Стілець офісний',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'kind': 'GOODS', 'vatRate': '20', 'defaultPrice': '600.0000'},
  },
  {
    'id': itemTableId,
    'code': 'Т-002',
    'name': 'Стіл письмовий',
    'isGroup': false,
    'parent': null,
    'deletionMark': false,
    'data': {'kind': 'GOODS', 'vatRate': '20', 'defaultPrice': '2500.0000'},
  },
];

/// The conditions over the profile of an organization (`Visibility` of the
/// server): a ФОП, a legal entity.
const _fopFlag = {'op': 'FLAG', 'name': 'entrepreneur'};
const _legalFlag = {'op': 'NOT', 'of': _fopFlag};

final catalogTypes = <JsonMap>[
  {
    'code': 'organization',
    'label': 'Організація',
    'labelPlural': 'Організації',
    'quick': ['code', 'name', 'edrpou'],
    'hierarchical': false,
    'orgScoped': false,
    'fields': [
      {
        'name': 'edrpou',
        'label': 'ЄДРПОУ',
        'kind': 'STRING',
        'required': true,
        // The wordings by the organization kind, as the server has them
        // (`OrganizationData`).
        'wordings': [
          {'applies': _fopFlag, 'label': 'РНОКПП', 'hint': '10 цифр'},
          {'applies': _legalFlag, 'label': 'Код ЄДРПОУ', 'hint': '8 цифр'},
        ],
      },
      {
        'name': 'ipn',
        'label': 'ІПН платника ПДВ',
        'kind': 'STRING',
        'hint': 'Юридична особа — 12 цифр, ФОП — 10 цифр (збігається з РНОКПП)',
        'wordings': [
          {'applies': _fopFlag, 'hint': '10 цифр (збігається з РНОКПП)'},
          {'applies': _legalFlag, 'hint': '12 цифр'},
        ],
      },
      {
        'name': 'address',
        'label': 'Адреса',
        'kind': 'STRING',
        'wordings': [
          {'applies': _fopFlag, 'label': 'Податкова адреса (місце проживання)'},
          {'applies': _legalFlag, 'label': 'Місцезнаходження'},
        ],
      },
      {
        'name': 'directorName',
        'label': 'Керівник для підпису',
        'kind': 'STRING',
        'hint': "Формат «Власне ім'я ПРІЗВИЩЕ», наприклад «Олег БОНДАРЕНКО»",
        'wordings': [
          {'applies': _fopFlag, 'label': 'ПІБ підприємця для підпису'},
        ],
      },
      {'name': 'vatPayer', 'label': 'Платник ПДВ', 'kind': 'BOOL'},
      // The flags of the profile with the labels of the card
      // (`OrganizationData`, `ProfileFlag::card_label`).
      {'name': 'hasInventory', 'label': 'Є запаси і товари', 'kind': 'BOOL'},
      {
        'name': 'hasProduction',
        'label': 'Є власне виробництво',
        'kind': 'BOOL',
      },
      {'name': 'hasRetail', 'label': 'Є роздрібна торгівля', 'kind': 'BOOL'},
      {'name': 'hasEmployees', 'label': 'Є наймані працівники', 'kind': 'BOOL'},
      {
        'name': 'hasForeignCurrency',
        'label': 'Є операції в іноземній валюті',
        'kind': 'BOOL',
      },
      {
        'name': 'hasFixedAssets',
        'label': 'Є основні засоби і НМА',
        'kind': 'BOOL',
      },
      {'name': 'hasTransport', 'label': 'Є транспорт', 'kind': 'BOOL'},
      {
        'name': 'hasConsignment',
        'label': 'Є комісія або давальницька сировина',
        'kind': 'BOOL',
      },
    ],
  },
  {
    'code': 'counterparty',
    'label': 'Контрагент',
    'labelPlural': 'Контрагенти',
    'quick': ['code', 'name', 'edrpou', 'kind'],
    'hierarchical': false,
    'orgScoped': false,
    'fields': [
      {
        'name': 'edrpou',
        'label': 'ЄДРПОУ / РНОКПП',
        'kind': 'STRING',
        'semantic': 'EDRPOU_OR_RNOKPP',
        'required': true,
        'summary': true,
      },
      {
        'name': 'kind',
        'label': 'Вид',
        'kind': 'ENUM',
        'required': true,
        'summary': true,
        'enumValues': [
          {'value': 'LEGAL', 'label': 'Юридична особа'},
          {'value': 'FOP', 'label': 'ФОП'},
          {'value': 'PERSON', 'label': 'Фізична особа'},
          {'value': 'NONRESIDENT', 'label': 'Нерезидент'},
        ],
      },
      {'name': 'vatPayer', 'label': 'Платник ПДВ', 'kind': 'BOOL'},
      {'name': 'iban', 'label': 'IBAN', 'kind': 'STRING'},
      {'name': 'address', 'label': 'Адреса', 'kind': 'TEXT'},
    ],
  },
  {
    'code': 'item',
    'label': 'Номенклатура',
    'labelPlural': 'Номенклатура',
    'quick': ['code', 'name', 'kind', 'defaultPrice'],
    'hierarchical': true,
    'orgScoped': false,
    'fields': [
      {
        'name': 'kind',
        'label': 'Вид',
        'kind': 'ENUM',
        'summary': true,
        'enumValues': [
          {'value': 'GOODS', 'label': 'Товар'},
          {'value': 'SERVICE', 'label': 'Послуга'},
        ],
      },
      {
        'name': 'defaultPrice',
        'label': 'Ціна',
        'kind': 'PRICE',
        'summary': true,
      },
    ],
  },
  {
    'code': 'warehouse',
    'label': 'Склад',
    'labelPlural': 'Склади',
    'quick': ['code', 'name'],
    'hierarchical': false,
    'orgScoped': true,
    'fields': <JsonMap>[],
  },
];

final salesInvoiceMeta = <String, Object?>{
  'code': 'trade.sales_invoice',
  'label': 'Реалізація товарів і послуг',
  'labelPlural': 'Реалізації товарів і послуг',
  'module': 'trade',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
      'required': true,
    },
    {
      'name': 'warehouse',
      'label': 'Склад',
      'kind': 'REF',
      'refType': 'warehouse',
    },
    {
      'name': 'vatMode',
      'label': 'ПДВ',
      'kind': 'ENUM',
      'enumValues': [
        {'value': 'ON_TOP', 'label': 'Зверху'},
        {'value': 'INCLUDED', 'label': 'У т.ч.'},
      ],
    },
  ],
  'tables': [
    {
      'name': 'goods',
      'label': 'Товари',
      'fields': [
        {
          'name': 'item',
          'label': 'Номенклатура',
          'kind': 'REF',
          'refType': 'item',
          'required': true,
        },
        {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY', 'required': true},
        {'name': 'price', 'label': 'Ціна', 'kind': 'PRICE'},
        {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT', 'readOnly': true},
        {'name': 'vat', 'label': 'ПДВ', 'kind': 'AMOUNT', 'readOnly': true},
      ],
    },
    {
      'name': 'services',
      'label': 'Послуги',
      'fields': [
        {'name': 'item', 'label': 'Послуга', 'kind': 'REF', 'refType': 'item'},
        {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
  'printable': true,
  // The total labels as the server declares them (`TradeTotals`).
  'totalLabels': [
    {'key': 'amount', 'label': 'Сума без ПДВ'},
    {'key': 'vat', 'label': 'ПДВ'},
    {'key': 'total', 'label': 'Всього'},
    {'key': 'totalUah', 'label': 'Всього, грн'},
    {'key': 'baseUah', 'label': 'База ПДВ, грн'},
    {'key': 'vatUah', 'label': 'ПДВ, грн'},
  ],
};

final documentTypes = <JsonMap>[
  salesInvoiceMeta,
  {
    'code': 'cash.bank_receipt',
    'label': 'Надходження на банківський рахунок',
    'labelPlural': 'Надходження на банківський рахунок',
    'module': 'cash',
    'fields': [
      {
        'name': 'counterparty',
        'label': 'Платник',
        'kind': 'REF',
        'refType': 'counterparty',
      },
      {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT', 'required': true},
    ],
    'tables': <JsonMap>[],
    'basedOn': ['trade.sales_invoice'],
    'postable': true,
  },
];

/// Sales invoice as the server returns it. `id: null` produces an unsaved
/// draft the way `doc.new` does: a generated id, empty number, version 0.
JsonMap invoiceJson({
  String status = 'DRAFT',
  String qty = '2.000',
  String? id = invoiceId,
}) {
  final saved = id != null;
  final doc = <String, Object?>{
    'id': id ?? draftId,
    'type': 'trade.sales_invoice',
    'org': orgId,
    'number': saved ? 'РН-000012' : '',
    'date': '2026-03-15',
    'seq': saved ? 41 : 0,
    'status': status,
    'deletionMark': false,
    'version': saved ? 3 : 0,
    'typeLabel': 'Реалізація товарів і послуг',
    r'org$': 'ТОВ «Приклад Трейд»',
    'basedOn': null,
    'comment': '',
    'header': {
      'counterparty': alphaId,
      r'counterparty$': 'ТОВ «Альфа»',
      'warehouse': warehouseId,
      r'warehouse$': 'Основний склад',
      'vatMode': 'ON_TOP',
    },
    'tables': {
      'goods': [
        {
          'item': itemChairId,
          r'item$': 'Стілець офісний',
          'qty': qty,
          'price': '600.0000',
        },
      ],
      'services': <JsonMap>[],
    },
    'totals': <String, Object?>{},
  };
  return recalcInvoice(doc);
}

/// Emulates the backend's `doc.recalculate` for `trade.sales_invoice`:
/// amount = qty × price (2 dp), VAT 20 % on top, total = amount + VAT.
JsonMap recalcInvoice(JsonMap doc) {
  final result = deepCopyMap(doc);
  final tables = asJsonMap(result['tables']);
  var amount = Decimal.zero;
  var vat = Decimal.zero;
  final goods = [for (final r in asJsonList(tables['goods'])) asJsonMap(r)];
  for (final row in goods) {
    final qty = Decimal.tryParse(row['qty']?.toString() ?? '') ?? Decimal.zero;
    final price =
        Decimal.tryParse(row['price']?.toString() ?? '') ?? Decimal.zero;
    final lineAmount = (qty * price).rescale(2);
    final lineVat = (lineAmount * Decimal.parse('0.2')).rescale(2);
    row['amount'] = lineAmount.toString();
    row['vat'] = lineVat.toString();
    amount += lineAmount;
    vat += lineVat;
  }
  for (final r in asJsonList(tables['services'])) {
    amount +=
        Decimal.tryParse(asJsonMap(r)['amount']?.toString() ?? '') ??
        Decimal.zero;
  }
  tables['goods'] = goods;
  result['tables'] = tables;
  result['totals'] = {
    'amount': amount.toStringAsFixed(2),
    'vat': vat.toStringAsFixed(2),
    'total': (amount + vat).toStringAsFixed(2),
  };
  return result;
}

final reportsMeta = <JsonMap>[
  {
    'code': 'trial_balance',
    'label': 'Оборотно-сальдова відомість',
    'module': 'engine',
    'params': [
      {
        'name': 'org',
        'label': 'Організація',
        'kind': 'REF',
        'refType': 'organization',
        'required': true,
      },
      {'name': 'from', 'label': 'Період з', 'kind': 'DATE', 'required': true},
      {'name': 'to', 'label': 'по', 'kind': 'DATE', 'required': true},
      {'name': 'account', 'label': 'Рахунок', 'kind': 'ACCOUNT'},
      {
        'name': 'showSubaccounts',
        'label': 'За субрахунками',
        'kind': 'BOOL',
        'default': true,
      },
    ],
  },
  {
    'code': 'account_card',
    'label': 'Картка рахунку',
    'module': 'engine',
    'params': [
      {
        'name': 'org',
        'label': 'Організація',
        'kind': 'REF',
        'refType': 'organization',
        'required': true,
      },
      {'name': 'from', 'label': 'Період з', 'kind': 'DATE'},
      {'name': 'to', 'label': 'по', 'kind': 'DATE'},
      {
        'name': 'account',
        'label': 'Рахунок',
        'kind': 'ACCOUNT',
        'required': true,
      },
    ],
  },
  {
    'code': 'inventory.stock_balance',
    'label': 'Залишки товарів',
    'module': 'inventory',
    'params': [
      {
        'name': 'org',
        'label': 'Організація',
        'kind': 'REF',
        'refType': 'organization',
      },
      {'name': 'date', 'label': 'На дату', 'kind': 'DATE'},
    ],
  },
];

const _tbColumns = [
  {'key': 'account', 'label': 'Рахунок', 'type': 'string'},
  {'key': 'openDr', 'label': 'Сальдо на початок Дт', 'type': 'amount'},
  {'key': 'turnDr', 'label': 'Оборот Дт', 'type': 'amount'},
  {'key': 'turnCr', 'label': 'Оборот Кт', 'type': 'amount'},
  {'key': 'closeDr', 'label': 'Сальдо на кінець Дт', 'type': 'amount'},
];

JsonMap _drill(String account) => {
  'kind': 'REPORT',
  'code': 'account_card',
  'params': {'account': account},
};

/// `report.keyBalance.list` at [date] (the end of the working period) of a
/// database whose key accounts have no balance, as the server returns it.
JsonMap keyBalancesOf(
  Object? date, {
  String money = '0.00',
  String opening = '0.00',
  String? openingNote,
}) => {
  'date': date ?? '2026-03-31',
  'accounts': [
    for (final a in ['30', '31', '36', '63', '681', '371'])
      {'account': a, 'debit': '0.00', 'credit': '0.00'},
  ],
  'money': money,
  'opening': opening,
  'openingNote': ?openingNote,
};

/// `report.keyBalance.list` for the goldens and the screen catalogue, which
/// show the figure of [trialBalanceResult] for every key account: 2 640,00 on
/// the debit of 30, 31, 36 and 371.
JsonMap demoKeyBalances(Object? date) => {
  ...keyBalancesOf(date, money: '5280.00'),
  'accounts': [
    for (final (a, dr) in [
      ('30', '2640.00'),
      ('31', '2640.00'),
      ('36', '2640.00'),
      ('63', '0.00'),
      ('681', '0.00'),
      ('371', '2640.00'),
    ])
      {'account': a, 'debit': dr, 'credit': '0.00'},
  ],
};

/// ОСВ: group 28 with child 281; 361 without children.
final trialBalanceResult = <String, Object?>{
  'title': 'Оборотно-сальдова відомість',
  'subtitle': '01.03.2026–31.03.2026',
  'columns': _tbColumns,
  'rows': [
    {
      'level': 0,
      'style': 'GROUP',
      'cells': {
        'account': '28',
        'openDr': '1000.00',
        'turnDr': '500.00',
        'turnCr': '300.00',
        'closeDr': '1200.00',
      },
      'drill': {'turnDr': _drill('28')},
      'children': [
        {
          'level': 1,
          'style': 'NORMAL',
          'cells': {
            'account': '281',
            'openDr': '1000.00',
            'turnDr': '500.00',
            'turnCr': '300.00',
            'closeDr': '1200.00',
          },
          'drill': {
            'account': _drill('281'),
            'turnDr': _drill('281'),
            'turnCr': _drill('281'),
          },
        },
      ],
    },
    {
      'level': 0,
      'style': 'NORMAL',
      'cells': {
        'account': '361',
        'openDr': '0.00',
        'turnDr': '1440.00',
        'turnCr': '0.00',
        'closeDr': '1440.00',
      },
      'drill': {'turnDr': _drill('361')},
    },
  ],
  'totals': {
    'openDr': '1000.00',
    'turnDr': '1940.00',
    'turnCr': '300.00',
    'closeDr': '2640.00',
  },
};

final accountCardResult = <String, Object?>{
  'title': 'Картка рахунку 281',
  'subtitle': '01.03.2026–31.03.2026',
  'columns': [
    {'key': 'date', 'label': 'Дата', 'type': 'date'},
    {'key': 'document', 'label': 'Документ', 'type': 'string'},
    {'key': 'dr', 'label': 'Дебет', 'type': 'amount'},
    {'key': 'cr', 'label': 'Кредит', 'type': 'amount'},
  ],
  'rows': [
    {
      'level': 0,
      'cells': {
        'date': '2026-03-15',
        'document': 'Реалізація РН-000012',
        'dr': '',
        'cr': '300.00',
      },
      'drill': {
        'document': {'kind': 'DOCUMENT', 'id': invoiceId},
      },
    },
  ],
  'totals': {'dr': '0.00', 'cr': '300.00'},
};

final movementsJson = <String, Object?>{
  'gl': [
    {
      'lineNo': 1,
      'source': 'primary',
      'sourceLabel': 'Документ',
      'date': '2026-03-15',
      'dr': '361',
      r'drSub$': ['ТОВ «Альфа»', 'Договір № 5'],
      'cr': '702',
      r'crSub$': <String>[],
      'amount': '1440.00',
      'content': 'Реалізація товарів',
    },
    {
      'lineNo': 2,
      'source': 'inventory.costing',
      // The server names a calculator without a label by its code.
      'sourceLabel': 'Розрахунок «inventory.costing»',
      'date': '2026-03-15',
      'dr': '902',
      r'drSub$': <String>[],
      'cr': '281',
      r'crSub$': ['Стілець офісний', 'Основний склад'],
      'amount': '300.00',
      'qty': '2.000',
      'content': 'Собівартість',
    },
  ],
  'registers': [
    {
      'register': 'stock',
      'label': 'Товари на складах',
      'dims': [
        {'name': 'warehouse', 'label': 'Склад', 'refType': 'warehouse'},
        {'name': 'item', 'label': 'Номенклатура', 'refType': 'item'},
      ],
      'resources': [
        {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY'},
        {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
      ],
      'rows': [
        {
          'date': '2026-03-15',
          'sign': -1,
          'lineNo': 1,
          'source': 'primary',
          'sourceLabel': 'Документ',
          'warehouse': warehouseId,
          r'warehouse$': 'Основний склад',
          'item': itemChairId,
          r'item$': 'Стілець офісний',
          'qty': '2.000',
          'amount': '300.00',
        },
      ],
    },
  ],
};

final relatedJson = <String, Object?>{
  'roots': [
    {
      'id': invoiceId,
      'type': 'trade.sales_invoice',
      'number': 'РН-000012',
      'date': '2026-03-15',
      'status': 'POSTED',
      'children': [
        {
          'id': paymentId,
          'type': 'cash.bank_receipt',
          'number': 'НБ-000004',
          'date': '2026-03-20',
          'status': 'DRAFT',
          'link': {'kind': 'BASED_ON', 'also': <String>[]},
          'children': <JsonMap>[],
        },
      ],
    },
  ],
};

final versionsJson = <JsonMap>[
  {
    'version': 1,
    'action': 'SAVE',
    'status': 'DRAFT',
    'changedAt': '2026-03-15T09:00:00Z',
  },
  {
    'version': 2,
    'action': 'POST',
    'status': 'POSTED',
    'changedAt': '2026-03-15T09:05:00Z',
  },
];

JsonMap page(List<JsonMap> items) => {'items': items, 'total': items.length};

/// FakeRpc with metadata, organizations and catalogs registered.
FakeRpc standardRpc() {
  final rpc = FakeRpc()
    // The «Нова організація» wizard asks what creating the organization would
    // post: nothing entered means nothing posted; a test of the balances
    // supplies the server answer it needs (`setup_wizard_fixtures.dart`).
    ..onValue('setup.preview', {
      'org': '',
      'documents': <Object?>[],
      'created': <Object?>[],
      'warnings': <Object?>[],
      'balance': null,
      'postings': <Object?>[],
      'derived': <Object?>[],
    })
    ..onValue('system.info.get', {
      'version': '0.1.0',
      'dbPath': 'demo.db',
      // The modules of the build, with the «Звіти» groups they declare.
      'modules': [
        {
          'code': 'engine',
          'label': 'Ядро',
          'reportGroup': 'Бухгалтерський облік',
        },
        {
          'code': 'print',
          'label': 'Друковані форми',
          'reportGroup': 'Друковані форми',
        },
        {
          'code': 'regforms',
          'label': 'Регламентована звітність',
          'reportGroup': 'Регламентована звітність',
        },
        {
          'code': 'trade',
          'label': 'Продаж і закупівля',
          'reportGroup': 'Торгівля',
        },
        {
          'code': 'inventory',
          'label': 'Склад і собівартість',
          'reportGroup': 'Склад',
        },
        {
          'code': 'production',
          'label': 'Виробництво',
          'reportGroup': 'Виробництво',
        },
        {
          'code': 'retail',
          'label': 'Роздрібна торгівля',
          'reportGroup': 'Роздрібна торгівля',
        },
        {
          'code': 'cash',
          'label': 'Банк і каса',
          'reportGroup': 'Грошові кошти',
        },
        {'code': 'vat', 'label': 'ПДВ', 'reportGroup': 'ПДВ'},
        {
          'code': 'assets',
          'label': 'Необоротні активи',
          'reportGroup': 'Необоротні активи',
        },
        {
          'code': 'payroll',
          'label': 'Зарплата і кадри',
          'reportGroup': 'Зарплата',
        },
        {
          'code': 'fop',
          'label': 'ФОП і єдиний податок',
          'reportGroup': 'ФОП і єдиний податок',
        },
        {
          'code': 'finance',
          'label': 'Кредити, депозити й оренда',
          'reportGroup': 'Кредити, депозити й оренда',
        },
        {
          'code': 'localtax',
          'label': 'Місцеві податки',
          'reportGroup': 'Місцеві податки',
        },
        {
          'code': 'fuel',
          'label': 'Транспорт і ПММ',
          'reportGroup': 'Транспорт і ПММ',
        },
        {
          'code': 'consignment',
          'label': 'Комісія і переробка',
          'reportGroup': 'Комісія і переробка',
        },
        {
          'code': 'statements',
          'label': 'Фінансова звітність',
          'reportGroup': 'Закриття і фінзвітність',
        },
        {
          'code': 'closing',
          'label': 'Закриття періоду',
          'reportGroup': 'Закриття і фінзвітність',
        },
        {'code': 'demo', 'label': 'Демо-дані', 'reportGroup': 'Демо-дані'},
        {
          'code': 'migration',
          'label': 'Перенесення з BAS / 1С',
          'reportGroup': 'Перенесення з BAS / 1С',
        },
      ],
      'today': '2026-03-20',
    })
    ..on('report.keyBalance.list', (p) => keyBalancesOf(p['date']))
    ..onValue('meta.catalogTypes', catalogTypes)
    ..onValue('meta.documentTypes', documentTypes)
    ..onValue('meta.reports', reportsMeta)
    ..onValue('meta.accounts', [
      {
        'code': '281',
        'name': 'Товари на складі',
        'kind': 'A',
        'parentCode': '28',
        'subconto': ['item', 'warehouse'],
      },
      {
        'code': '361',
        'name': 'Розрахунки з вітчизняними покупцями',
        'kind': 'AP',
        'parentCode': '36',
        'subconto': ['counterparty'],
      },
    ]);
  rpc.on('catalog.list', (p) {
    final source = switch (p['type']) {
      'organization' => organizations,
      'counterparty' => counterparties,
      'item' => items,
      _ => <JsonMap>[],
    };
    final search = (p['search'] as String?)?.toLowerCase();
    final includeDeleted = p['includeDeleted'] == true;
    final filtered = [
      for (final i in source)
        if ((includeDeleted || i['deletionMark'] != true) &&
            (search == null ||
                i['name'].toString().toLowerCase().contains(search)))
          i,
    ];
    return page(filtered);
  });
  rpc.on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])));
  rpc.on(
    'setup.taxOption.list',
    (p) => setupTaxOptions(
      p['kind'] == 'FOP',
      atStateRegistration: setupAtStateRegistration(p),
    ),
  );
  rpc.on('setup.profileDefault.get', setupDefaults);
  rpc.on('setup.balanceTables.get', (_) => setupBalanceTables());
  fakeSections(rpc);
  return rpc;
}

/// `setup.balanceTables.get` as the server answers it: some of the leaf
/// accounts of class 4 of chart № 291 with the side of their usual balance, 471
/// for the vacation reserve with «у т. ч. ЄСВ», and the taxes of the seeded
/// «Податки» catalog with the accounts of their cards.
JsonMap setupBalanceTables() {
  JsonMap account(String code, String name, String side) => {
    'account': code,
    r'account$': name,
    'side': side,
  };
  JsonMap tax(String code, String name, String account) => {
    'tax': code,
    'name': name,
    'account': account,
  };
  return {
    'equity': {
      'accounts': [
        account('401', 'Статутний капітал', 'CREDIT'),
        account('402', 'Пайовий капітал', 'CREDIT'),
        account('411', 'Дооцінка (уцінка) основних засобів', 'CREDIT'),
        account('421', 'Емісійний дохід', 'CREDIT'),
        account('422', 'Інший вкладений капітал', 'CREDIT'),
        account('43', 'Резервний капітал', 'CREDIT'),
        account('441', 'Прибуток нерозподілений', 'CREDIT'),
        account('442', 'Непокриті збитки', 'DEBIT'),
        account('46', 'Неоплачений капітал', 'DEBIT'),
        {
          ...account('471', 'Забезпечення виплат відпусток', 'CREDIT'),
          'fields': [
            {'key': 'esv', 'label': 'у т. ч. ЄСВ'},
          ],
          'policyOption': 'payroll.vacationReserve',
        },
      ],
      'newRow': account('401', 'Статутний капітал', 'CREDIT'),
    },
    'taxes': {
      'taxes': [
        tax('pdfo', 'ПДФО', '641'),
        tax('military_levy', 'Військовий збір', '642'),
        tax('esv', 'ЄСВ', '651'),
        tax('vat', 'ПДВ', '641'),
        tax('profit_tax', 'Податок на прибуток', '641'),
        tax('single_tax_legal', 'Єдиний податок з юридичних осіб', '641'),
        tax('single_tax_fop', 'Єдиний податок з фізичних осіб', '641'),
        tax('military_levy_fop', 'Військовий збір ФОП', '642'),
        tax('esv_self', 'ЄСВ за себе (ФОП)', '651'),
        tax('pdfo_fop', 'ПДФО ФОП (загальна система)', '641'),
      ],
      'newRow': account('641', 'Розрахунки за податками', 'CREDIT'),
    },
  };
}

/// `setup.profileDefault.get` as the server answers it. The policy options
/// follow the profile of the draft: production gives the weighted average, a
/// new legal entity classes 8 and 9, the period of the profit tax is the year,
/// and an employer that is not a micro-enterprise has the vacation reserve on.
/// The profile flags go by the kind (`ORG_PROFILE_FLAGS`). Then come the flags
/// that switch something on (`App::card_flags_switching`, every flag of the
/// card of any kind of person, except «Є наймані працівники» of a ФОП of the
/// 1st group: пп. 1 п. 291.4 ПКУ).
JsonMap setupDefaults(JsonMap p) {
  final fop = p['kind'] == 'FOP';
  final group1 = fop && p['taxSystem'] == 'SINGLE_1';
  final profile = p['profile'] is Map
      ? p['profile']! as Map
      : const <Object?, Object?>{};
  final micro =
      p['enterpriseCategory'] == 'MICRO' || p['reportingFramework'] == 'MICRO';
  final employer = profile['hasEmployees'] != false;
  return {
    'policy': fop
        ? const <String, Object?>{}
        : {
            'inventoryMethod': profile['hasProduction'] == true
                ? 'AVERAGE'
                : 'FIFO',
            'costs': {'scheme': 'CLASS8_AND_9'},
            'closing': {'profitTaxPeriod': 'YEAR'},
            if (employer && !micro) 'payroll': {'vacationReserve': true},
          },
    'profile': {
      'hasInventory': true,
      'hasProduction': false,
      'hasRetail': false,
      'hasEmployees': !fop,
      'hasForeignCurrency': false,
      'hasFixedAssets': !fop,
      'hasTransport': false,
      'hasConsignment': false,
    },
    'switchingFlags': [
      'hasInventory',
      'hasProduction',
      'hasRetail',
      if (!group1) 'hasEmployees',
      'hasForeignCurrency',
      'hasFixedAssets',
      'hasTransport',
      'hasConsignment',
    ],
  };
}

/// Whether the params of `setup.taxOption.list` name a state registration
/// within the accounting, as the server reads them
/// (`begins_at_state_registration`: `registrationDate` on or after `date`).
bool setupAtStateRegistration(JsonMap p) {
  final reg = p['registrationDate'];
  final date = p['date'];
  return reg is String && (date is! String || reg.compareTo(date) >= 0);
}

/// The server's rejection of the 3 % rate from the state registration
/// (`ProfileRules`).
const setupRate3RegistrationRefusal =
    "З дати державної реєстрації новостворений суб'єкт господарювання може "
    'обрати лише ставку групи 3 без ПДВ (пп. 298.1.2 ПКУ): ставку 3 % '
    'обирають після реєстрації платником ПДВ, з першого числа кварталу '
    '(пп. 4 п. 293.8 ПКУ). Оберіть 5 %, а перехід на 3 % оформіть '
    '«Податковим статусом» з підставою «Реєстрація платником ПДВ»';

/// `setup.taxOption.list {kind, date, registrationDate}` as the server answers
/// it: the profile rules; the rates of the 3rd group with their percentages on
/// the date by the norms of the `fop` module; and from the state registration
/// no 3 %, with the rejection.
JsonMap setupTaxOptions(bool fop, {bool atStateRegistration = false}) {
  const rates = [
    {
      'code': 'WITHOUT_VAT',
      'label': '5 % доходу — неплатник ПДВ (пп. 2 п. 293.3 ПКУ)',
      'vatPayer': false,
    },
    {
      'code': 'WITH_VAT',
      'label': '3 % доходу — платник ПДВ (пп. 1 п. 293.3 ПКУ)',
      'vatPayer': true,
    },
  ];
  JsonMap system(String code, String label, {bool vatChoice = false}) => {
    'code': code,
    'label': label,
    'rates': code != 'SINGLE_3'
        ? const <JsonMap>[]
        : atStateRegistration
        ? rates.take(1).toList()
        : rates,
    'ratesRefusal': code == 'SINGLE_3' && atStateRegistration
        ? setupRate3RegistrationRefusal
        : null,
    'vatChoice': vatChoice,
    // A legal entity can be a resident on any system, a ФОП never.
    'diiaCity': !fop,
    'employeesRefusal': code == 'SINGLE_1'
        ? 'Платник єдиного податку 1 групи не використовує праці найманих '
              'осіб (пп. 1 п. 291.4 ПКУ)'
        : null,
  };
  return {
    'systems': [
      if (!fop) system('GENERAL', 'Загальна', vatChoice: true),
      system('SINGLE_3', 'Єдиний податок, група 3'),
      if (fop) system('SINGLE_2', 'Єдиний податок, група 2'),
      if (fop) system('SINGLE_1', 'Єдиний податок, група 1'),
    ],
    'diiaCityRefusal': fop
        ? 'Резидентом Дія Сіті може бути лише юридична особа (ст. 5 Закону '
              '№ 1667-IX)'
        : null,
  };
}

DocumentTypeMeta get salesInvoiceType =>
    DocumentTypeMeta.fromJson(salesInvoiceMeta);

/// The standard commands of a postable document type as the server sends them
/// (`actions` of `meta.documentTypes`, backend `platform/meta/actions.rs`):
/// their questions belong to the type and are the same for all its documents.
List<JsonMap> serverDocumentActions() => [
  {
    'id': 'create',
    'standard': 'CREATE',
    'label': 'Створити',
    'scope': 'LIST',
    'method': 'doc.new',
  },
  {
    'id': 'copy',
    'standard': 'COPY',
    'label': 'Скопіювати',
    'method': 'doc.copy',
  },
  {'id': 'edit', 'standard': 'EDIT', 'label': 'Записати', 'method': 'doc.save'},
  {
    'id': 'markDeletion',
    'standard': 'MARK_DELETION',
    'label': 'Позначити на вилучення',
    'method': 'doc.markDeleted',
    'destructive': true,
    'confirm':
        'Позначити документ на вилучення? Проведення документа буде скасовано.',
  },
  {'id': 'post', 'standard': 'POST', 'label': 'Провести', 'method': 'doc.post'},
  {
    'id': 'unpost',
    'standard': 'UNPOST',
    'label': 'Скасувати проведення',
    'method': 'doc.unpost',
    'destructive': true,
    'confirm': 'Скасувати проведення документа? Його рухи буде вилучено.',
  },
];

/// [documentTypes] with the server's [serverDocumentActions] on each type.
List<JsonMap> get documentTypesWithServerActions => [
  for (final t in documentTypes)
    {...t, if (t['postable'] == true) 'actions': serverDocumentActions()},
];

/// The groups of the single tax as the conditions of the server name them
/// (`mod-fop` `model/visibility.rs`).
const _group3 = {'op': 'FLAG', 'name': 'singleTax3'};
const _legalSingle = {
  'op': 'ALL',
  'of': [_legalFlag, _group3],
};
const _fopGroup3 = {
  'op': 'ALL',
  'of': [_fopFlag, _group3],
};
const _fopGroups12 = {
  'op': 'ALL',
  'of': [
    _fopFlag,
    {
      'op': 'ANY',
      'of': [
        {'op': 'FLAG', 'name': 'singleTax1'},
        {'op': 'FLAG', 'name': 'singleTax2'},
      ],
    },
  ],
};

/// The hint for an amount carried over from the last [blank] return.
String _carried(String what, String blank, String row, String next) =>
    '$what — рядок $row декларації $blank за останній звітний період до '
    'початку обліку: стане рядком $next наступної декларації (наростаючим '
    'підсумком з початку року)';

/// «Вступні дані єдиного податку» (`fop.opening`) as `meta.documentTypes`
/// describes it: the wordings of its fields by payer (`mod-fop`
/// `documents/fop_opening/texts.rs`) and the organizations its fields and
/// tables are for. The «Нова організація» wizard takes the texts of its «Дохід
/// з початку року» tab from it.
final fopOpeningMeta = <String, Object?>{
  'code': 'fop.opening',
  'label': 'Вступні дані єдиного податку',
  'labelPlural': 'Вступні дані єдиного податку',
  'module': 'fop',
  'fields': [
    {
      'name': 'singleTax',
      'label': 'ЄП за попередній звітний період, грн',
      'kind': 'AMOUNT',
      'hint':
          'Єдиний податок, нарахований у декларації за останній звітний '
          'період до початку обліку',
      'applies': _group3,
      'wordings': [
        {
          'applies': _legalSingle,
          'hint': _carried('Єдиний податок', 'J0103509', '8', '9'),
        },
        {
          'applies': _fopGroup3,
          'hint': _carried('Єдиний податок', 'F0103309', '12', '13'),
        },
      ],
    },
    {
      'name': 'militaryLevy',
      'label': 'ВЗ за попередній звітний період, грн',
      'kind': 'AMOUNT',
      'hint':
          'Військовий збір, нарахований у декларації за останній звітний '
          'період до початку обліку',
      'applies': _group3,
      'wordings': [
        {
          'applies': _legalSingle,
          'hint': _carried('Військовий збір', 'J0103509', '19', '20'),
        },
        {
          'applies': _fopGroup3,
          'hint': _carried('Військовий збір', 'F0103309', '23', '24'),
        },
      ],
    },
  ],
  'tables': [
    {
      'name': 'quarters',
      'label': 'Дохід з початку року до початку обліку',
      'fields': [
        {'name': 'quarter', 'label': 'Квартал', 'kind': 'ENUM'},
        {
          'name': 'income',
          'label': 'Ставка групи',
          'kind': 'AMOUNT',
          'hint': 'Дохід кварталу за ставкою групи, грн',
          'wordings': [
            {
              'applies': _legalSingle,
              'label': 'Ставка групи',
              'hint':
                  'Дохід кварталу за ставкою 3 % або 5 % за даними '
                  'бухгалтерського обліку, грн (ст. 292, п. 293.3 ПКУ)',
            },
            {
              'applies': _fopGroup3,
              'label': 'Ставка групи',
              'hint':
                  'Дохід кварталу за ставкою 3 % або 5 % з книги обліку '
                  'доходів, грн (п. 293.3 ПКУ)',
            },
            {
              'applies': _fopGroups12,
              'label': 'Дохід',
              'hint':
                  'Дохід кварталу в межах ліміту групи з книги обліку '
                  'доходів, грн (п. 291.4 ПКУ)',
            },
          ],
        },
        {
          'name': 'incomeExcess',
          'label': 'Підвищена ставка',
          'kind': 'AMOUNT',
          'hint': 'Дохід кварталу за підвищеною ставкою, грн',
          'wordings': [
            {
              'applies': _legalSingle,
              'label': 'Подвійна ставка',
              'hint':
                  'Дохід кварталу за подвійною ставкою, грн: подвійний '
                  'розмір ставок п. 293.3 ПКУ — 10 % для ставки 5 %, 6 % для '
                  'ставки 3 % (п. 293.5 ПКУ)',
            },
            {
              'applies': _fopGroup3,
              'label': 'Ставка 15 %',
              'hint':
                  'Дохід кварталу за ставкою 15 %, грн: понад ліміт або з '
                  'порушенням умов групи (п. 293.4 ПКУ)',
            },
            {
              'applies': _fopGroups12,
              'label': 'Понад ліміт',
              'hint':
                  'Дохід кварталу понад ліміт групи, грн: оподатковується за '
                  'ставкою 15 % (п. 293.4 ПКУ)',
            },
          ],
        },
      ],
    },
    {
      'name': 'esvMonths',
      'label': 'ЄСВ за себе за місяці до початку обліку',
      'applies': _fopFlag,
      'fields': <JsonMap>[],
    },
    {
      'name': 'fixedMonths',
      'label': 'ЄП і ВЗ груп 1–2 за місяці до початку обліку',
      'applies': _fopGroups12,
      'fields': <JsonMap>[],
    },
  ],
  'postable': true,
};
