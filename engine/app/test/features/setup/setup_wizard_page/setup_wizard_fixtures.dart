// The drafts and steps that the «Нова організація» wizard tests start from:
// those of the core (setup_wizard_page_test.dart) and those of the module parts
// (`vat/vat_setup/`, `fop/fop_setup/`…).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import 'setup_wizard_page_harness.dart';

/// Steps 1–7 of a VAT-paying ТОВ starting in January 2026.
Future<void> fillUpToBalances(
  SetupWizardPageHarness w, {
  int startMonth = 1,
}) async {
  await w.chooseKind('llc');
  await w.next();

  // Requisites: «Далі» rejects empty required fields.
  await w.next();
  expect(w, showsText('Не заповнено поле «Місцезнаходження»'));
  await w.type(
    'requisites.fullName',
    'Товариство з обмеженою відповідальністю «Моя тестова»',
  );
  // The short name is derived.
  expect(w, showsText('ТОВ «Моя тестова»'));
  await w.type('requisites.code', '34554321');
  expect(w, showsText('Контрольний розряд не збігається — перевірте код'));
  await w.type('requisites.code', '34554325');
  await w.type('requisites.address', 'м. Київ, вул. Прикладна, 1');
  await w.type('requisites.directorName', 'Олена ТЕСТОВА');
  await w.type('requisites.accountantName', 'Ірина ПРИКЛАДНА');
  await w.next();

  expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
  await w.next();

  await w.toggle('vat.vatPayer');
  await w.type('vat.ipn', '345543226543');
  await w.type('vat.registrationDate', '01.01.2020');
  await w.next();

  expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
  await typeVacationReservePercent(w);
  await w.next();
  await w.next();

  // Start of accounting: January 2026 (or [startMonth]).
  await w.pickStart(startMonth);
  if (startMonth == 1) {
    expect(w.screen, showsTextContaining('31.12.2025', times: null));
  }
  await w.next();
}

/// Types the vacation reserve percent if the step asks for it: an employer that
/// is not a micro-enterprise cannot pass «Облікова політика» without it.
/// Without the option metadata the step asks nothing.
Future<void> typeVacationReservePercent(SetupWizardPageHarness w) async {
  if (w.field('policy.payroll.vacationReservePercent').exists) {
    await w.type('policy.payroll.vacationReservePercent', '8,5');
  }
}

/// The server's response to `setup.preview` and `org.create`: the «Введення
/// залишків» [entries] `[Дт, Кт, сума, аналітика…]`; the balance through 00,
/// that is the debit balances [dr] (the turnover of Кт 00) and the credit ones
/// [cr]; the [warnings] `(field, message)`; and the values the server [derived]
/// for the blank fields `(field, value, note)`. The wizard shows them as they
/// are: the test is that the numbers on the screen are the server's.
JsonMap setupAnswer({
  List<List<String>> entries = const [],
  String? dr,
  String? cr,
  String difference = '0.00',
  List<(String, String)> warnings = const [],
  List<(String, String, String)> derived = const [],
  String org = '',
}) => {
  'org': org,
  'documents': [if (entries.isNotEmpty) 'doc-opening'],
  'created': [
    if (entries.isNotEmpty)
      {
        'kind': 'document',
        'type': 'opening_balance',
        'id': 'doc-opening',
        'name': 'ВЗ-000001',
      },
  ],
  'warnings': [
    for (final (field, message) in warnings)
      {'field': field, 'message': message},
  ],
  'balance': dr == null
      ? null
      : {'dr': dr, 'cr': cr ?? dr, 'difference': difference},
  'postings': [
    if (entries.isNotEmpty)
      {
        'id': 'doc-opening',
        'type': 'opening_balance',
        'title': 'Введення залишків',
        'number': 'ВЗ-000001',
        'date': '2025-12-31',
        'entries': [
          for (final e in entries)
            {
              'dr': e[0],
              'cr': e[1],
              'amount': e[2],
              'drSub': e[0] == '00' ? const <String>[] : e.skip(3).toList(),
              'crSub': e[0] == '00' ? e.skip(3).toList() : const <String>[],
              'content': '',
            },
        ],
      },
  ],
  'derived': [
    for (final (field, value, note) in derived)
      {'field': field, 'value': value, 'note': note},
  ],
};

/// A ТОВ on the general system with its requisites filled, at [step].
JsonMap llcSetupDraft(String step, {JsonMap requisites = const {}}) => {
  'version': 2,
  'legalForm': 'llc',
  'step': step,
  'requisites': {
    'fullName': 'Товариство «Рахунки»',
    'shortName': 'ТОВ «Рахунки»',
    'code': '34554325',
    'address': 'м. Київ',
    'directorName': 'Олена ТЕСТОВА',
    'accountantName': 'Оксана СИДОРЕНКО',
    ...requisites,
  },
  'tax': {'taxSystem': 'GENERAL', 'profitTaxPeriod': 'QUARTER'},
  'vat': {'vatPayer': false},
  'policy': {'inventoryMethod': 'FIFO', 'assetThreshold': '20000.00'},
  'start': {'date': '2026-02-01', 'setLockDate': false},
};

/// A policy option as `meta.policyOptions` returns it.
JsonMap _option(
  String module,
  String label,
  JsonMap field, {
  String cls = 'ELEMENT',
  bool setup = true,
  bool flat = false,
  String? group,
  String? clause,
}) => {
  'module': module,
  'moduleLabel': label,
  'class': cls,
  if (setup) 'setup': true,
  if (flat) 'flat': true,
  'group': ?group,
  'field': field,
  if (clause != null)
    'clause': {'number': clause, 'section': flat ? 'core' : module},
};

/// The `meta.policyOptions` that the «Облікова політика» step is built from:
/// the options the wizard asks for (`setup: true`), namely the inventory
/// method, the cost accounts, the two of «Необоротні активи», the vacation
/// reserve and the doubtful debts reserve (a group of the closing, with its
/// table), and those it does not ask for: an option without `setup` and the two
/// that the tax step asks for.
final setupPolicyOptions = <JsonMap>[
  _option('payroll', 'Зарплата', {
    'name': 'vacationReserve',
    'label': 'Забезпечення виплат відпусток (471)',
    'kind': 'BOOL',
    'default': false,
  }, clause: '9.1'),
  _option('payroll', 'Зарплата', {
    'name': 'vacationReservePercent',
    'label': 'Забезпечення виплат відпусток, % ФОП з ЄСВ',
    'kind': 'DECIMAL',
    'visibleWhen': {
      'field': 'vacationReserve',
      'in': ['true'],
    },
  }, clause: '9.2'),
  _option(
    'payroll',
    'Зарплата',
    {
      'name': 'nightPercent',
      'label': 'Доплата за нічні, %',
      'kind': 'DECIMAL',
      'default': '20',
    },
    cls: 'ORG_SETTING',
    setup: false,
  ),
  _option('assets', 'Необоротні активи', {
    'name': 'assetThreshold',
    'label': 'Вартісна межа малоцінних необоротних активів, грн',
    'kind': 'AMOUNT',
    'default': '20000.00',
  }, clause: '8.1'),
  _option('assets', 'Необоротні активи', {
    'name': 'mnmaMethod',
    'label': 'Знос МНМА',
    'kind': 'ENUM',
    'default': '100',
    'enumValues': [
      {'value': '100', 'label': '100 % у першому місяці'},
      {'value': '50_50', 'label': '50 % / 50 %'},
    ],
  }, clause: '8.2'),
  _option('costs', 'Облік витрат', {
    'name': 'scheme',
    'label': 'Рахунки обліку витрат',
    'kind': 'ENUM',
    'default': 'CLASS9',
    'enumValues': [
      {'value': 'CLASS8_AND_9', 'label': 'Класи 8 і 9'},
      {'value': 'CLASS9', 'label': 'Лише клас 9'},
    ],
  }, clause: '4.1'),
  _option(
    'closing',
    'Закриття періоду',
    {
      'name': 'profitTaxPeriod',
      'label': 'Звітний період з податку на прибуток',
      'kind': 'ENUM',
      'default': 'YEAR',
      'enumValues': [
        {'value': 'QUARTER', 'label': 'Квартал'},
        {'value': 'YEAR', 'label': 'Рік'},
      ],
    },
    cls: 'ORG_SETTING',
    clause: '12.8',
  ),
  _option(
    'closing',
    'Закриття періоду',
    {
      'name': 'applyTaxDifferences',
      'label': 'Застосовувати податкові різниці',
      'kind': 'BOOL',
      'default': false,
    },
    cls: 'TAX_CHOICE',
    clause: '12.9',
  ),
  _option('closing', 'Закриття періоду', {
    'name': 'period',
    'label': 'Періодичність визначення резерву',
    'kind': 'ENUM',
    'default': 'YEAR',
    'enumValues': [
      {'value': 'YEAR', 'label': 'На річну дату балансу'},
      {'value': 'QUARTER', 'label': 'На кожну квартальну дату балансу'},
    ],
  }, group: 'doubtfulDebts'),
  _option(
    'closing',
    'Закриття періоду',
    {
      'name': 'method',
      'label': 'Резерв сумнівних боргів: метод',
      'kind': 'ENUM',
      'enumValues': [
        {'value': 'NONE', 'label': 'Не створювати'},
        {'value': 'ABSOLUTE', 'label': 'За абсолютною сумою'},
        {'value': 'AGING', 'label': 'За коефіцієнтом сумнівності'},
      ],
    },
    group: 'doubtfulDebts',
    clause: '12.4',
  ),
  _option('closing', 'Закриття періоду', {
    'name': 'agingBuckets',
    'label': 'Групи заборгованості за строками непогашення',
    'kind': 'COMPOSITE',
    'multiple': true,
    'visibleWhen': {
      'field': 'method',
      'in': ['AGING'],
    },
    'parts': [
      {'name': 'overDays', 'label': 'Понад днів', 'kind': 'INT'},
      {'name': 'rate', 'label': 'Коефіцієнт сумнівності', 'kind': 'DECIMAL'},
    ],
  }, group: 'doubtfulDebts'),
  _option(
    'core',
    'Основні положення',
    {
      'name': 'inventoryMethod',
      'label': 'Оцінка запасів при вибутті',
      'kind': 'ENUM',
      'required': true,
      'default': 'FIFO',
      'enumValues': [
        {'value': 'FIFO', 'label': 'ФІФО'},
        {'value': 'AVERAGE', 'label': 'Середньозважена собівартість'},
      ],
    },
    flat: true,
    clause: '1.1',
  ),
  _option(
    'core',
    'Основні положення',
    {
      'name': 'allowNegativeStock',
      'label': "Дозволити від'ємні залишки запасів",
      'kind': 'BOOL',
      'default': false,
    },
    cls: 'ORG_SETTING',
    setup: false,
    flat: true,
    clause: '1.2',
  ),
];
