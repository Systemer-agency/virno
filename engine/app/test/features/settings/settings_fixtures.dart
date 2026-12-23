// The fake server of the settings tests: the norms of the legislation, the
// accounting policy, the lock date and the database reset.
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';

/// `effect` / `basis` of `norms.versions.list`: what the server says about a
/// version.
JsonMap _state(String code, String label, String outcome, String hint) => {
  'code': code,
  'label': label,
  'outcome': outcome,
  'hint': hint,
};

final JsonMap _act = _state(
  'ENACTED',
  'Нормативний акт',
  'NEUTRAL',
  'Значення з прийнятого нормативного акта',
);
final JsonMap _draft = _state(
  'PROPOSED',
  'Проєкт акта',
  'ATTENTION',
  'Значення з проєкту акта, який ще не прийнято: розрахунки його не беруть',
);
JsonMap _current(String interval) => _state(
  'CURRENT',
  'Діє зараз',
  'DONE',
  'Діє на 20.03.2026 ($interval): розрахунки операцій цих дат беруть це '
      'значення',
);

/// `availableActions` of one action.
List<JsonMap> _may(String id, {String? reason}) => [
  {'id': id, 'enabled': reason == null, 'reason': ?reason},
];

/// The refusal without the right of the write (special:setup).
const noSetupReason =
    'Немає права «Налаштування обліку». Ваші ролі: Перегляд звітів. Право '
    'дають ролі «Адміністратор», «Головний бухгалтер». Зверніться до '
    'адміністратора бази.';

/// Today (system.info.get) is 20.03.2026. The norm versions the server keeps,
/// by code (`norms.versions.list`, oldest first as the server sends them):
/// * min_wage: 8 000,00 of 2025 (past); the built-in 8 647,00 of 2026
///   overridden by the accountant's 9 000,00 (in force); the draft 9 546,00 of
///   2027;
/// * esv_max_base_mult: 15 from 2018, interrupted by the temporary 20 of
///   2025–2026, resumes on 01.01.2027;
/// * vat_rates: the list of rates: 20 and 7 from 2014; 20, 7 and 14 from
///   01.03.2021 (in force).
final normVersions = <String, List<JsonMap>>{
  'min_wage': [
    {
      'code': 'min_wage',
      'validFrom': '2025-01-01',
      'validTo': '2025-12-31',
      'value': '8000.00',
      'valueLabel': '8 000,00',
      'status': 'ENACTED',
      'act': 'Закон про Держбюджет-2025',
      'legalRef': 'ст. 8',
      'origin': 'BUILTIN',
      'inForce': false,
      'intervals': [
        {'from': '2025-01-01', 'to': '2025-12-31'},
      ],
      'effect': _state(
        'PAST',
        'Діяло до 31.12.2025',
        'NEUTRAL',
        'Діяло з 01.01.2025 по 31.12.2025',
      ),
      'basis': _act,
    },
    {
      'code': 'min_wage',
      'validFrom': '2026-01-01',
      'validTo': null,
      'value': '8647.00',
      'valueLabel': '8 647,00',
      'status': 'ENACTED',
      'act': 'Закон про Держбюджет-2026',
      'legalRef': 'ст. 8',
      'redaction': '2026-01-01',
      'origin': 'BUILTIN',
      'inForce': false,
      'effect': _state(
        'OVERRIDDEN',
        'Перекрита вашою',
        'NEUTRAL',
        'Вбудована версія з 01.01.2026: на цю дату діє ваша версія',
      ),
      'basis': _act,
      'availableActions': _may('acceptBuiltin'),
    },
    {
      'code': 'min_wage',
      'validFrom': '2026-01-01',
      'validTo': null,
      'value': '9000.00',
      'valueLabel': '9 000,00',
      'status': 'ENACTED',
      'legalRef': 'Наказ про облікову політику',
      'origin': 'USER',
      'inForce': true,
      'intervals': [
        {'from': '2026-01-01'},
      ],
      'effect': _current('з 01.01.2026'),
      'basis': _act,
      'availableActions': _may('withdraw'),
    },
    {
      'code': 'min_wage',
      'validFrom': '2027-01-01',
      'validTo': null,
      'value': '9546.00',
      'valueLabel': '9 546,00',
      'status': 'PROPOSED',
      'act': 'Проєкт Закону про Держбюджет-2027',
      'origin': 'BUILTIN',
      'inForce': false,
      'effect': _state(
        'FUTURE',
        'Діятиме з 01.01.2027',
        'PENDING',
        'Може діяти з 01.01.2027, якщо проєкт приймуть',
      ),
      'basis': _draft,
    },
  ],
  'esv_max_base_mult': [
    {
      'code': 'esv_max_base_mult',
      'validFrom': '2018-01-01',
      'validTo': null,
      'value': '15',
      'valueLabel': '15',
      'status': 'ENACTED',
      'act': 'Закон № 2148-VIII',
      'legalRef': 'Закон № 2464-VI, п. 4 ч. 1 ст. 1',
      'origin': 'BUILTIN',
      'inForce': false,
      'intervals': [
        {'from': '2018-01-01', 'to': '2024-12-31'},
        {'from': '2027-01-01'},
      ],
      'effect': _state(
        'RESUMES',
        'Діятиме знову з 01.01.2027',
        'PENDING',
        'Діє з 01.01.2018 по 31.12.2024, з 01.01.2027: на 20.03.2026 діє інша '
            'версія',
      ),
      'basis': _act,
    },
    {
      'code': 'esv_max_base_mult',
      'validFrom': '2025-01-01',
      'validTo': '2026-12-31',
      'value': '20',
      'valueLabel': '20',
      'status': 'ENACTED',
      'act': 'Закон № 4059-IX',
      'legalRef': 'ст. 39',
      'origin': 'BUILTIN',
      'inForce': true,
      'intervals': [
        {'from': '2025-01-01', 'to': '2026-12-31'},
      ],
      'effect': _current('з 01.01.2025 по 31.12.2026'),
      'basis': _act,
    },
  ],
  'vat_rates': [
    {
      'code': 'vat_rates',
      'validFrom': '2014-04-01',
      'validTo': '2021-02-28',
      'value':
          '[{"code": "20", "percent": 20, "standard": true}, '
          '{"code": "7", "percent": 7, "standard": false}]',
      'valueLabel': 'перелік: 2 рядки',
      'status': 'ENACTED',
      'act': 'Закон № 1166-VII',
      'origin': 'BUILTIN',
      'inForce': false,
      'intervals': [
        {'from': '2014-04-01', 'to': '2021-02-28'},
      ],
      'effect': _state(
        'PAST',
        'Діяло до 28.02.2021',
        'NEUTRAL',
        'Діяло з 01.04.2014 по 28.02.2021',
      ),
      'basis': _act,
    },
    {
      'code': 'vat_rates',
      'validFrom': '2021-03-01',
      'validTo': null,
      'value':
          '[{"code": "20", "percent": 20, "standard": true}, '
          '{"code": "7", "percent": 7, "standard": false}, '
          '{"code": "14", "percent": 14, "standard": false}]',
      'valueLabel': 'перелік: 3 рядки',
      'status': 'ENACTED',
      'act': 'Закон № 1115-IX',
      'origin': 'BUILTIN',
      'inForce': true,
      'intervals': [
        {'from': '2021-03-01'},
      ],
      'effect': _current('з 01.03.2021'),
      'basis': _act,
    },
  ],
};

/// `effective` of `norms.list` and `norms.effective.get` of a code.
JsonMap normOnDate(String code, String date) => switch (code) {
  'min_wage' => {
    'code': code,
    'date': date,
    'state': 'IN_FORCE',
    'label':
        '9 000,00 — ваша версія з 01.01.2026, Наказ про облікову політику; '
        'вбудована — 8 647,00',
    'valueLabel': '9 000,00',
    'overrides': '8 647,00',
    'validFrom': '2026-01-01',
    'origin': 'USER',
    'legalRef': 'Наказ про облікову політику',
  },
  'esv_max_base_mult' => {
    'code': code,
    'date': date,
    'state': 'IN_FORCE',
    'label': '20 — вбудована версія з 01.01.2025, Закон № 4059-IX, ст. 39',
    'valueLabel': '20',
    'validFrom': '2025-01-01',
    'origin': 'BUILTIN',
    'act': 'Закон № 4059-IX',
    'legalRef': 'ст. 39',
  },
  'vat_rates' => {
    'code': code,
    'date': date,
    'state': 'IN_FORCE',
    'label':
        'перелік: 3 рядки — вбудована версія з 01.03.2021, Закон № 1115-IX',
    'valueLabel': 'перелік: 3 рядки',
    'validFrom': '2021-03-01',
    'origin': 'BUILTIN',
    'act': 'Закон № 1115-IX',
  },
  _ => {
    'code': code,
    'date': date,
    'state': 'NOT_IN_FORCE',
    'label': 'Норма на ${date.split('-').reversed.join('.')} не діє',
  },
};

/// `norms.list`: a norm of each form, and a family of codes that the screen
/// leaves out. [set] in `availableActions` is «Нова версія».
List<JsonMap> normsList(String date, {String? reason}) => [
  {
    'code': 'min_wage',
    'label': 'Мінімальна заробітна плата (місячна)',
    'kind': 'AMOUNT',
    'scale': 2,
    'form': 'VALUE',
    'unit': 'UAH',
    'unitLabel': 'грн',
    'group': 'PAYROLL',
    'groupLabel': 'Зарплата і кадри',
    'withoutVersion': 'UNSET',
    'owner': 'engine',
    'readBy': [
      {'code': 'payroll.esv', 'label': 'ЄСВ', 'owner': 'payroll'},
    ],
    'effective': normOnDate('min_wage', date),
    'hasOwnVersion': true,
    'availableActions': _may('set', reason: reason),
  },
  {
    'code': 'esv_max_base_mult',
    'label': 'Максимальна база ЄСВ, кількість мінімальних зарплат',
    'kind': 'DECIMAL',
    'form': 'VALUE',
    'unit': 'MULTIPLE',
    'unitLabel': 'кратність',
    'group': 'PAYROLL',
    'groupLabel': 'Зарплата і кадри',
    'withoutVersion': 'UNSET',
    'owner': 'engine',
    'effective': normOnDate('esv_max_base_mult', date),
    'hasOwnVersion': false,
    'availableActions': _may('set', reason: reason),
  },
  {
    'code': 'vat_rates',
    'label': 'Ставки ПДВ, що діють',
    'kind': 'LIST',
    'form': 'LIST',
    'group': 'VAT',
    'groupLabel': 'Податок на додану вартість',
    'withoutVersion': 'UNSET',
    'owner': 'engine',
    'columns': [
      {'name': 'code', 'label': 'Код графи', 'unit': 'CODE'},
      {'name': 'percent', 'label': 'Відсоток', 'unit': 'PERCENT'},
      {'name': 'standard', 'label': 'Основна', 'unit': 'FLAG'},
    ],
    'effective': normOnDate('vat_rates', date),
    'hasOwnVersion': false,
    'availableActions': _may('set', reason: reason),
  },
  {
    'code': 'vat.reg_deadline_regime',
    'label': 'Режим строків реєстрації ПН',
    'kind': 'CODE',
    'form': 'CHOICE',
    'group': 'VAT',
    'groupLabel': 'Податок на додану вартість',
    'withoutVersion': 'NOT_IN_FORCE',
    'owner': 'vat',
    'choices': [
      {'code': 'STANDARD', 'label': 'звичайний'},
      {'code': 'MARTIAL', 'label': 'воєнний стан'},
    ],
    'effective': normOnDate('vat.reg_deadline_regime', date),
    'hasOwnVersion': false,
    'availableActions': _may('set', reason: reason),
  },
  {
    'code': 'statements.eur_avg_rate_',
    'label': 'Середньорічний курс євро',
    'kind': 'DECIMAL',
    'form': 'VALUE',
    'group': 'STATEMENTS',
    'groupLabel': 'Фінансова звітність',
    'owner': 'statements',
    'prefix': 'statements.eur_avg_rate_',
    'hasOwnVersion': false,
  },
];

const _closedWarning =
    'Після збереження «потребує перезакриття»: ТОВ «Ромашка» — березень 2026';

/// The response to a write; [months] are the closed months it touches.
JsonMap normWrite(
  JsonMap p, {
  List<JsonMap> months = const [],
  bool mayTouchClosed = true,
  String? reason,
}) {
  final trial = p['trial'] == true;
  return {
    'ok': !trial,
    if (trial) 'trial': true,
    if (months.isNotEmpty) 'closedMonths': months,
    if (months.isNotEmpty) ...{
      'warning': _closedWarning,
      'notices': [
        {
          'field': '',
          'message': _closedWarning,
          'code': 'engine.norm_change_touches_closed_months',
          'fix': {
            'kind': 'ACTION',
            'target': 'METHOD',
            'method': 'closing.month.close',
            'how': 'Підтвердьте запис і перезакрийте названі місяці',
          },
        },
      ],
    },
    'mayTouchClosed': mayTouchClosed,
    if (months.isNotEmpty && !mayTouchClosed) 'reason': ?reason,
  };
}

/// The closed March of ТОВ «Ромашка» a version of 01.03.2026 touches.
const marchClosed = <JsonMap>[
  {
    'org': 'org-1',
    'orgName': 'ТОВ «Ромашка»',
    'periods': ['2026-03'],
  },
];

/// `norms.versions.diff` of the rates of 01.03.2021: «14» was added.
final vatRatesDiff = <String, Object?>{
  'code': 'vat_rates',
  'columns': [
    {'name': 'code', 'label': 'Код графи', 'unit': 'CODE'},
    {'name': 'percent', 'label': 'Відсоток', 'unit': 'PERCENT'},
    {'name': 'standard', 'label': 'Основна', 'unit': 'FLAG'},
  ],
  'before': normVersions['vat_rates']![0],
  'after': normVersions['vat_rates']![1],
  'added': [
    {'code': '14', 'percent': 14, 'standard': false},
  ],
  'removed': <JsonMap>[],
  'changed': [
    {
      'key': '7',
      'before': {'code': '7', 'percent': 7, 'standard': false},
      'after': {'code': '7', 'percent': 7, 'standard': true},
      'cells': ['standard'],
    },
  ],
  'unchanged': 1,
};

/// `audit.entry.list` of the norm min_wage: the accountant's version.
final normJournal = <String, Object?>{
  'items': [
    {
      'id': 7,
      'action': 'SET',
      'actionLabel': 'Записано версію норми законодавства',
      'entity': 'NORM',
      'entityId': 'min_wage',
      'label': 'Мінімальна заробітна плата (місячна)',
      'at': '2026-03-18T09:15:00Z',
      'user': {'id': 'u1', 'name': 'Олена Бухгалтер'},
      'opId': 41,
      'opTitle': 'norms.versions.set',
      'details': {
        'code': 'min_wage',
        'validFrom': '2026-01-01',
        'before': null,
        'after': '9000.00',
      },
    },
  ],
};

final policy = <String, Object?>{
  'org': orgId,
  'validFrom': '2026-01-01',
  'inventoryMethod': 'FIFO',
  'allowNegativeStock': false,
  'close79Monthly': false,
  // Module options are in the sections of the modules that own them.
  'assets': {'assetThreshold': '20000.00', 'mnmaMethod': '100'},
  'closing': {'profitTaxPeriod': 'YEAR', 'applyTaxDifferences': false},
  // Module-specific key unknown to the client: must survive a save.
  'vatCashMethod': false,
};

/// A norm of a clause as the server sends it.
JsonMap _norm(String act, String article, [String? redaction]) => {
  'act': act,
  'article': article,
  'redaction': ?redaction,
  'verified': redaction != null,
};

/// An option of the accounting core (`flat`) with its clause `1.<no>`.
JsonMap _core(int no, JsonMap field, {JsonMap? norm, bool printed = true}) => {
  'module': 'core',
  'moduleLabel': 'Основні положення',
  'field': field,
  'flat': true,
  'clause': {
    'number': '1.$no',
    'section': 'core',
    'norm': ?norm,
    if (!printed) 'printed': false,
  },
};

/// An option of a module section (`policy.<module>.<name>`) with its clause
/// `<section>.<no>`.
JsonMap _module(
  String module,
  String label,
  String clause,
  JsonMap field, {
  JsonMap? norm,
  bool printed = true,
}) => {
  'module': module,
  'moduleLabel': label,
  'field': field,
  'clause': {
    'number': clause,
    'section': module,
    'norm': ?norm,
    if (!printed) 'printed': false,
  },
};

/// A requisite of the order (`policy.engine.*`): no clause.
JsonMap _requisite(JsonMap field) => {
  'module': 'engine',
  'moduleLabel': 'Реквізити наказу',
  'field': field,
};

/// A shortened `meta.policyOptions` (with the core) as the server sends it: the
/// core, the requisites of the order, two options of the payroll section (one
/// printed in the appendix, section 13) and an option whose norm is not checked
/// yet. The server sends the core after the modules; the form orders the
/// sections by their numbers.
final policyOptions = <JsonMap>[
  {
    'module': 'payroll',
    'moduleLabel': 'Зарплата',
    'field': {
      'name': 'nightPercent',
      'label': 'Доплата за нічні, %',
      'kind': 'DECIMAL',
      'default': '20',
    },
    'clause': {
      'number': '13.1',
      'section': 'pay_terms',
      'norm': _norm('КЗпП', 'ст. 108', '2026-11-04'),
    },
  },
  {
    'module': 'payroll',
    'moduleLabel': 'Зарплата',
    'field': {
      'name': 'vacationReserve',
      'label': 'Резерв відпусток (471)',
      'kind': 'BOOL',
      'default': false,
    },
    'clause': {
      'number': '9.1',
      'section': 'payroll',
      'norm': _norm("НП(С)БО 11 «Зобов'язання»", 'п. 12', '2020-11-03'),
    },
  },
  {
    'module': 'vat',
    'moduleLabel': 'ПДВ',
    'field': {
      'name': 'exportBaseRate',
      'label': 'Курс бази ПН 0 % при експорті',
      'kind': 'ENUM',
      'enumValues': [
        {'value': 'CUSTOMS', 'label': 'Курс НБУ на дату митної декларації'},
        {'value': 'PAYMENT', 'label': 'Курс НБУ на дату оплати'},
      ],
      'default': 'CUSTOMS',
    },
    'clause': {
      'number': '7.2',
      'section': 'vat',
      'norm': _norm('ПКУ', 'п. 187.1'),
    },
  },
  _core(1, {
    'name': 'inventoryMethod',
    'label': 'Оцінка запасів при вибутті',
    'kind': 'ENUM',
    'required': true,
    'default': 'FIFO',
    'enumValues': [
      {'value': 'FIFO', 'label': 'ФІФО'},
      {'value': 'AVERAGE', 'label': 'Середньозважена собівартість'},
    ],
  }, norm: _norm('НП(С)БО 9 «Запаси»', 'п. 16', '2023-01-01')),
  _core(2, {
    'name': 'allowNegativeStock',
    'label': "Дозволити від'ємні залишки запасів",
    'kind': 'BOOL',
    'default': false,
  }, printed: false),
  _module(
    'closing',
    'Закриття періоду',
    '12.8',
    {
      'name': 'profitTaxPeriod',
      'label': 'Звітний період з податку на прибуток',
      'kind': 'ENUM',
      'required': true,
      'default': 'YEAR',
      'enumValues': [
        {'value': 'QUARTER', 'label': 'Квартал'},
        {'value': 'YEAR', 'label': 'Рік'},
      ],
    },
    norm: _norm('ПКУ', 'п. 137.4, п. 137.5', '2026-11-01'),
    printed: false,
  ),
  _module('closing', 'Закриття періоду', '12.9', {
    'name': 'applyTaxDifferences',
    'label': 'Застосовувати податкові різниці',
    'kind': 'BOOL',
    'default': false,
  }, norm: _norm('ПКУ', 'пп. 134.1.1 абз. 8', '2026-11-01')),
  _core(5, {
    'name': 'close79Monthly',
    'label': 'Закривати рахунок 79 щомісяця',
    'kind': 'BOOL',
    'default': false,
  }, norm: _norm('Інструкція № 291', 'рахунок 79', '2025-12-23')),
  _module('assets', 'Необоротні активи', '8.3', {
    'name': 'assetThreshold',
    'label': 'Вартісна межа необоротних активів, грн',
    'kind': 'AMOUNT',
    'required': true,
    'default': '20000.00',
  }, norm: _norm('НП(С)БО 7 «Основні засоби»', 'п. 5.2', '2022-07-29')),
  _module('assets', 'Необоротні активи', '8.4', {
    'name': 'mnmaMethod',
    'label': 'Амортизація МНМА',
    'kind': 'ENUM',
    'required': true,
    'default': '100',
    'enumValues': [
      {'value': '100', 'label': '100 % у першому місяці використання'},
      {'value': '50_50', 'label': '50 % при введенні, 50 % при вибутті'},
    ],
  }, norm: _norm('НП(С)БО 7 «Основні засоби»', 'п. 27', '2022-07-29')),
  _requisite({
    'name': 'orderNumber',
    'label': 'Наказ про облікову політику: номер',
    'kind': 'STRING',
  }),
  _requisite({
    'name': 'orderDate',
    'label': 'Наказ про облікову політику: дата',
    'kind': 'DATE',
  }),
  _requisite({
    'name': 'orderPlace',
    'label': 'Наказ про облікову політику: місце складання',
    'kind': 'STRING',
  }),
  _requisite({
    'name': 'changeGround',
    'label': 'Підстава зміни облікової політики',
    'kind': 'TEXT',
  }),
];

/// The notice of the `accounting_policy` report for a policy without its own
/// order.
const draftNotice =
    'Номер і дату наказу не вказано: облікова політика типова, наказом не '
    'затверджена, тож форма друкується з позначкою «ПРОЄКТ»';

/// [draftNotice] as the server sends it: a notice of the catalogue with its
/// action.
const draftNoticeJson = <String, Object?>{
  'field': '',
  'message': draftNotice,
  'code': 'engine.policy_order_not_approved',
  'fix': {
    'kind': 'ACTION',
    'target': 'POLICY',
    'option': 'engine.orderNumber',
    'how': 'Вкажіть номер і дату наказу в реквізитах наказу облікової політики',
  },
};

/// `report.run {code: accounting_policy}`: two sections, the vacation
/// reserve switched off with the ground the order names, and [notices].
JsonMap policyOrderResult({List<JsonMap> notices = const [draftNoticeJson]}) =>
    {
      'title': 'Наказ про облікову політику',
      'subtitle':
          'ТОВ «Ромашка»; редакція з 01.01.2026; типова, наказом не '
          'затверджена',
      'columns': [
        {'key': 'no', 'label': '№', 'type': 'STRING'},
        {'key': 'text', 'label': 'Пункт', 'type': 'TEXT'},
        {'key': 'value', 'label': 'Значення', 'type': 'STRING'},
        {'key': 'norm', 'label': 'Норма', 'type': 'STRING'},
      ],
      'rows': [
        {
          'level': 0,
          'style': 'GROUP',
          'cells': {'no': '1', 'text': 'Основні положення'},
          'children': [
            {
              'level': 1,
              'cells': {
                'no': '1.1',
                'text': 'Оцінка запасів при вибутті',
                'value': 'ФІФО',
                'norm': 'НП(С)БО 9 «Запаси», п. 16',
              },
            },
          ],
        },
        {
          'level': 0,
          'style': 'GROUP',
          'cells': {'no': '9', 'text': 'Зарплата'},
          'children': [
            {
              'level': 1,
              'cells': {
                'no': '9.1',
                'text': 'Резерв відпусток (471)',
                'value':
                    'ні — забезпечення на оплату відпусток не створюється; за '
                    'розд. I п. 7 НП(С)БО 25 таке право мають лише '
                    'мікропідприємства й непідприємницькі товариства',
                'norm': "НП(С)БО 11 «Зобов'язання», п. 12",
              },
            },
          ],
        },
      ],
      'notices': notices,
    };

FakeRpc settingsRpc({String? lockDate = '2026-02-28'}) {
  var lock = lockDate;
  final rpc = standardRpc()
    ..on('norms.list', (p) => normsList(p['date'] as String? ?? '2026-03-20'))
    ..on(
      'norms.versions.list',
      (p) => normVersions[p['code']] ?? const <JsonMap>[],
    )
    ..on(
      'norms.effective.get',
      (p) => normOnDate(p['code']! as String, p['date']! as String),
    )
    ..on('norms.versions.set', normWrite)
    ..on('norms.versions.withdraw', normWrite)
    ..on('norms.versions.acceptBuiltin', normWrite)
    ..onValue('norms.versions.diff', vatRatesDiff)
    ..onValue('audit.entry.list', normJournal)
    ..on('period.lock.get', (p) => {'org': p['org'], 'lockDate': lock})
    ..on('period.lock.set', (p) {
      lock = p['date'] as String?;
      return {'org': p['org'], 'lockDate': lock};
    })
    ..onValue('policy.get', policy)
    ..onValue('meta.policyOptions', policyOptions)
    ..on(
      'report.run',
      (p) => p['code'] == 'accounting_policy'
          ? policyOrderResult()
          : throw StateError('report ${p['code']}'),
    )
    ..on(
      'policy.set',
      (p) => {
        ...asJsonMap(p['policy']),
        'validFrom': p['validFrom'],
        'org': p['org'],
      },
    )
    ..onValue('system.reset', {'ok': true});
  return rpc;
}

/// A declaration of a setting of the program as `settings.list` sends it
/// (without the current value).
JsonMap _setting({
  required String code,
  required String label,
  required String description,
  required String module,
  required String group,
  required String groupLabel,
  required String unit,
  required String unitLabel,
  required Object defaultValue,
  int? min,
  int? max,
  String level = 'BASE',
}) => {
  'code': code,
  'label': label,
  'description': description,
  'module': module,
  'group': group,
  'groupLabel': groupLabel,
  'unit': unit,
  'unitLabel': unitLabel,
  'default': defaultValue,
  'min': ?min,
  'max': ?max,
  'level': level,
};

/// The program settings used by the tests: four from the build (days, a list of
/// days, a percent, kilobytes of the core) and two made up for the tests, a
/// flag and an organization-level setting.
final programSettingDefs = <JsonMap>[
  _setting(
    code: 'cash.advance_report_window_days',
    label: 'Вікно пошуку авансових звітів, днів',
    description:
        'Скільки днів після дня розрахунку шукати авансові звіти з рядками, '
        'оплаченими готівкою того дня',
    module: 'cash',
    group: 'MONEY',
    groupLabel: 'Гроші: банк, каса, підзвітні особи',
    unit: 'DAYS',
    unitLabel: 'днів',
    defaultValue: 60,
    min: 1,
    max: 366,
  ),
  _setting(
    code: 'trade.aging_intervals_days',
    label: 'Інтервали прострочення боргу, днів',
    description: 'Межі колонок звіту «Стан розрахунків» за днями прострочення',
    module: 'trade',
    group: 'TRADE',
    groupLabel: 'Розрахунки з контрагентами',
    unit: 'DAYS_LIST',
    unitLabel: 'днів, за зростанням',
    defaultValue: [30, 60, 90],
    min: 1,
    max: 3650,
  ),
  _setting(
    code: 'fop.income_limit_warning_percent',
    label: 'Поріг попередження про ліміт доходу, %',
    description: 'З якої частки ліміту доходу ФОП панель попереджає',
    module: 'fop',
    group: 'FOP',
    groupLabel: 'ФОП і єдиний податок',
    unit: 'PERCENT',
    unitLabel: '%',
    defaultValue: 80,
    min: 1,
    max: 100,
  ),
  _setting(
    code: 'attachment.max_kb',
    label: 'Найбільший розмір вкладення, КБ',
    description: 'Файл, більший за це значення, до документа не прикріпити',
    module: 'engine',
    group: 'GENERAL',
    groupLabel: 'Загальні',
    unit: 'KILOBYTES',
    unitLabel: 'КБ',
    defaultValue: 20480,
    min: 1,
    max: 23552,
  ),
  _setting(
    code: 'hr.remind_overdue',
    label: 'Нагадувати про прострочені строки',
    description: 'Чи показує кадрова діагностика строки, що вже минули',
    module: 'payroll',
    group: 'PAYROLL',
    groupLabel: 'Зарплата і кадри',
    unit: 'FLAG',
    unitLabel: 'так або ні',
    defaultValue: true,
  ),
  _setting(
    code: 'hr.term_reminder_days',
    label: 'Горизонт нагадувань про строки, днів',
    description: 'За скільки днів до кінця строку нагадувати про нього',
    module: 'payroll',
    group: 'PAYROLL',
    groupLabel: 'Зарплата і кадри',
    unit: 'DAYS',
    unitLabel: 'днів',
    defaultValue: 7,
    min: 0,
    max: 90,
    level: 'ORGANIZATION',
  ),
];

/// The error of `settings.set` for a value outside the bounds (1001, the
/// field `value`).
RpcException _outside(String message) => RpcException(
  code: RpcErrorCode.validation,
  message: 'Налаштування не змінено',
  data: {
    'kind': 'VALIDATION',
    'messages': [
      {'code': 'OUT_OF_RANGE', 'pointer': '/value', 'message': message},
    ],
  },
);

/// [settingsRpc] with the program settings: `settings.list`, `settings.set`
/// (the bounds checked as the server does), `settings.reset` and `api.method`
/// of `settings.set` for the caller ([canWrite]; the roles that give the right
/// are «Головний бухгалтер» and «Адміністратор»). [stored] holds the changed
/// values, `(code, org)` → value (`''` means the database); the test reads and
/// seeds it.
FakeRpc programSettingsRpc({
  bool canWrite = true,
  Map<(String, String), Object?>? stored,
}) {
  final values = stored ?? <(String, String), Object?>{};
  JsonMap? defOf(String code) =>
      programSettingDefs.where((d) => d['code'] == code).firstOrNull;
  JsonMap row(JsonMap def, String? org) {
    final code = def['code']! as String;
    final own = org != null && def['level'] == 'ORGANIZATION'
        ? values[(code, org)]
        : null;
    final base = values[(code, '')];
    final (value, origin) = own != null
        ? (own, 'ORGANIZATION')
        : base != null
        ? (base, 'BASE')
        : (def['default'], 'DEFAULT');
    return {
      ...def,
      'value': value,
      'changed': origin != 'DEFAULT',
      'origin': origin,
      if (origin != 'DEFAULT') ...{
        'updatedAt': '2026-03-20T10:15:00',
        'updatedBy': 'Олена Бухгалтерська',
      },
    };
  }

  return settingsRpc()
    ..on(
      'settings.list',
      (p) => [
        for (final d in programSettingDefs)
          if (p['module'] == null || d['module'] == p['module'])
            row(d, p['org'] as String?),
      ],
    )
    ..on('settings.set', (p) {
      final def = defOf(p['code']! as String)!;
      final value = p['value'];
      final (min, max) = (def['min'] as int?, def['max'] as int?);
      if (value is int &&
          ((min != null && value < min) || (max != null && value > max))) {
        throw _outside('значення $value поза межами: від $min до $max');
      }
      final org = p['org'] as String?;
      values[(def['code']! as String, org ?? '')] = value;
      return row(def, org);
    })
    ..on('settings.reset', (p) {
      final def = defOf(p['code']! as String)!;
      final org = p['org'] as String?;
      values.remove((def['code']! as String, org ?? ''));
      return row(def, org);
    })
    ..on(
      'api.method',
      (p) => {
        'method': {'name': p['name']},
        'available': canWrite,
        if (!canWrite) ...{
          'reason':
              'Немає права «Налаштування програми». Ваші ролі: Казначей. '
              'Право дають ролі «Головний бухгалтер», «Адміністратор». '
              'Зверніться до адміністратора бази.',
          'need': {
            'permission': 'special:settings',
            'grantedBy': [
              {'code': 'chief_accountant', 'label': 'Головний бухгалтер'},
              {'code': 'administrator', 'label': 'Адміністратор'},
            ],
          },
        },
        'accessHash': 'acc:1',
      },
    );
}
