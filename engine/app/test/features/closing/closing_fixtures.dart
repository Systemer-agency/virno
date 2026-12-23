// closing.* fixtures shaped like the answers of the server.
import 'package:oblik/core/format/plural.dart';
import 'package:oblik/core/json.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';

const closingDocId = '0192f000-0000-7000-8000-0000000000f1';

/// `meta.closingSteps` as registered by the modules.
final closingStepsMeta = <JsonMap>[
  {
    'code': 'close_income_expense',
    'label': 'Закриття доходів і витрат',
    'order': 70,
    'scope': 'EVERY_MONTH',
  },
  {
    'code': 'fx_revaluation',
    'label': 'Переоцінка валютних коштів',
    'order': 10,
    'scope': 'EVERY_MONTH',
  },
  {
    'code': 'assets.depreciation',
    'label': 'Нарахування амортизації',
    'order': 20,
    'scope': 'EVERY_MONTH',
    'processors': stepProcessors['assets.depreciation'],
  },
  {
    'code': 'closing.overhead_allocation',
    'label': 'Розподіл загальновиробничих витрат',
    'order': 40,
    'scope': 'EVERY_MONTH',
  },
  {
    'code': 'closing.profit_tax',
    'label': 'Податок на прибуток',
    'order': 80,
    'scope': 'QUARTER_END',
  },
  {
    'code': 'close_79',
    'label': 'Закриття рахунку 79',
    'order': 90,
    'scope': 'YEAR_END',
  },
];

/// The processors the server names for a step (`processors` of
/// `meta.closingSteps` and of the `closing.month.get` steps): «Розрахунок за
/// активами» next to the depreciation (mod-assets).
const stepProcessors = {
  'assets.depreciation': ['assets.depreciation.preview'],
};

/// The processors of the year (`processors` of `closing.month.list`):
/// «Перевірити собівартість» of the step `inventory.costing_check` (mod-inventory).
const yearProcessors = ['inventory.costing.check'];

JsonMap stepJson(
  String code,
  String label,
  String status, {
  List<JsonMap> diagnostics = const [],
  String? ranAt = '2026-04-02T09:15:00Z',
}) => {
  'code': code,
  'label': label,
  'status': status,
  'diagnostics': diagnostics,
  'ranAt': ranAt,
  'processors': ?stepProcessors[code],
};

JsonMap monthJson(
  String period,
  String status, {
  String? lockDate,
  List<JsonMap> steps = const [],
}) => {
  'period': period,
  'status': status,
  'lockDate': lockDate,
  'steps': steps,
  // A closed month has its document «Закриття місяця» (`docId`).
  if (status == 'CLOSED') 'docId': closingDocIdOf(period),
};

/// The id of the document «Закриття місяця» of a closed [period] of the
/// fixture.
String closingDocIdOf(String period) =>
    '0192f000-0000-7000-8000-0000000c${period.replaceAll('-', '')}';

final overheadError = <String, Object?>{
  'severity': 'ERROR',
  'code': 'overhead_base_zero',
  'message':
      'Розподіл ЗВВ, березень: база «Пряма з/п» для «Цех 1» = 0, а на 91 — '
      '54 300 грн',
  'cause': 'Стаття «Оплата праці виробничих» не має ознаки «пряма»',
  'fix': 'Позначте статтю як пряму і повторіть закриття',
  'link': {'kind': 'DOCUMENT', 'id': invoiceId},
};

final vatWarning = <String, Object?>{
  'severity': 'WARNING',
  'code': 'vat_643_mismatch',
  'message': 'Сальдо 643 не дорівнює сумі незакритих авансів',
  'cause': 'Аванс від ТОВ «Альфа» не має податкової накладної',
  'fix': 'Сформуйте податкову накладну на аванс',
  'link': {
    'kind': 'REPORT',
    'code': 'account_card',
    'params': {'account': '643'},
  },
};

final infoNote = <String, Object?>{
  'severity': 'INFO',
  'code': 'fx_none',
  'message': 'Валютних залишків немає',
};

List<JsonMap> _doneSteps() => [
  stepJson('fx_revaluation', 'Переоцінка валютних коштів', 'SKIPPED'),
  stepJson('assets.depreciation', 'Нарахування амортизації', 'DONE'),
  stepJson('close_income_expense', 'Закриття доходів і витрат', 'DONE'),
];

/// January and February closed, March open with an error and a warning;
/// April–December are absent from the response.
JsonMap statusMarchOpen() => {
  'months': [
    monthJson('2026-01', 'CLOSED', lockDate: '2026-01-31', steps: _doneSteps()),
    monthJson('2026-02', 'CLOSED', lockDate: '2026-02-28', steps: _doneSteps()),
    monthJson(
      '2026-03',
      'OPEN',
      steps: [
        stepJson(
          'fx_revaluation',
          'Переоцінка валютних коштів',
          'SKIPPED',
          diagnostics: [infoNote],
        ),
        stepJson('assets.depreciation', 'Нарахування амортизації', 'DONE'),
        stepJson(
          'closing.overhead_allocation',
          'Розподіл загальновиробничих витрат',
          'ERROR',
          diagnostics: [overheadError],
        ),
        stepJson(
          'vat.control',
          'Контроль ПДВ',
          'DONE',
          diagnostics: [vatWarning],
        ),
        stepJson(
          'close_income_expense',
          'Закриття доходів і витрат',
          'PENDING',
          ranAt: null,
        ),
      ],
    ),
  ],
};

/// January–April closed, May needs re-closing, the rest open.
JsonMap statusMayStale() => {
  'months': [
    for (final (period, lock) in [
      ('2026-01', '2026-01-31'),
      ('2026-02', '2026-02-28'),
      ('2026-03', '2026-03-31'),
      ('2026-04', '2026-04-30'),
    ])
      monthJson(period, 'CLOSED', lockDate: lock, steps: _doneSteps()),
    monthJson('2026-05', 'NEEDS_RECLOSE', steps: _doneSteps()),
  ],
};

JsonMap _entry(String dr, String cr, String amount, String content) => {
  'lineNo': 1,
  'dr': dr,
  'cr': cr,
  'amount': amount,
  'content': content,
};

/// A `closing.month.preview` / `closing.month.close` result: 2 + 0 + 3
/// movements, the entries of the steps, and no register movements.
JsonMap runResult({bool error = false}) => {
  'closed': !error,
  'preview': false,
  if (error)
    'error':
        'Березень 2026 не закрито: крок «Розподіл ЗВВ» завершився з '
        'помилкою',
  'steps': [
    {
      'code': 'fx_revaluation',
      'status': 'SKIPPED',
      'movements': 0,
      'skipReason':
          'Залишків в іноземній валюті немає або їх уже оцінено за курсом '
          'НБУ на кінець місяця',
    },
    {
      'code': 'assets.depreciation',
      'status': 'DONE',
      'movements': 2,
      'entries': [
        _entry('92', '131', '1000.00', 'Амортизація ноутбука'),
        _entry('91', '131', '500.00', 'Амортизація верстата'),
      ],
    },
    {
      'code': 'closing.overhead_allocation',
      'status': error ? 'ERROR' : 'DONE',
      'movements': error ? 0 : 3,
      'entries': [
        if (!error) ...[
          _entry('23', '91', '300.00', 'Розподіл ЗВВ'),
          _entry('23', '91', '150.00', 'Розподіл ЗВВ'),
          _entry('23', '91', '50.00', 'Розподіл ЗВВ'),
        ],
      ],
      'diagnostics': [if (error) overheadError],
    },
  ],
};

/// `months[].summary` of `closing.month.list`: the steps by status and their
/// diagnostics by severity.
JsonMap summaryOf(List<Object?> steps) {
  int count(bool Function(JsonMap) test) =>
      steps.whereType<JsonMap>().where(test).length;
  int severity(String s) => steps.whereType<JsonMap>().fold(
    0,
    (n, step) =>
        n +
        ((step['diagnostics'] as List<Object?>?) ?? const [])
            .whereType<JsonMap>()
            .where((d) => d['severity'] == s)
            .length,
  );
  return {
    'steps': steps.length,
    'done': count((s) => s['status'] == 'DONE'),
    'skipped': count((s) => s['status'] == 'SKIPPED'),
    'failed': count((s) => s['status'] == 'ERROR'),
    'pending': count((s) => s['status'] == 'PENDING'),
    'errors': severity('ERROR'),
    'warnings': severity('WARNING'),
    'infos': severity('INFO'),
  };
}

/// A month of a fixture as `closing.month.get` returns it, with its steps and
/// their summary.
JsonMap monthDetail(JsonMap month) => {
  ...month,
  'summary': summaryOf((month['steps'] as List<Object?>?) ?? const []),
};

/// A status fixture as `closing.month.list` returns it: the months with the
/// summary of their steps but without the steps, the commands of every month
/// (`availableActions`, from [fakePlan] unless the fixture gives its own) and
/// the counts of the year.
JsonMap compactStatus(JsonMap status) {
  final months = _fixtureMonths(status);
  return {
    ...status,
    'months': [
      for (final m in (status['months'] as List<Object?>).whereType<JsonMap>())
        {
          ...monthDetail(m),
          'availableActions':
              m['availableActions'] ??
              _monthActions(status, m['period'] as String),
        }..remove('steps'),
    ],
    'counts': status['counts'] ?? _counts(months),
  };
}

/// The statuses of the twelve months of 2026 in a fixture (an absent month is
/// open).
Map<String, String> _fixtureMonths(JsonMap status) {
  final given = {
    for (final m in (status['months'] as List<Object?>).whereType<JsonMap>())
      m['period'] as String: m['status'] as String,
  };
  return {
    for (var month = 1; month <= 12; month++)
      '2026-${month.toString().padLeft(2, '0')}':
          given['2026-${month.toString().padLeft(2, '0')}'] ?? 'OPEN',
  };
}

JsonMap _counts(Map<String, String> months) {
  int n(String s) => months.values.where((v) => v == s).length;
  return {
    'accounting': 12 - n('BEFORE_START'),
    'closed': n('CLOSED'),
    'needsReclose': n('NEEDS_RECLOSE'),
    'open': n('OPEN'),
    'beforeStart': n('BEFORE_START'),
  };
}

List<JsonMap> _monthActions(JsonMap status, String period) {
  final months = _fixtureMonths(status);
  final closed = [
    for (final e in months.entries)
      if (e.value == 'CLOSED' || e.value == 'NEEDS_RECLOSE') e.key,
  ];
  final plan = fakePlan(status, period);
  final own = months[period] ?? 'OPEN';
  final last = closed.lastOrNull;
  // The rules of `closing.month.preview` (the server's `sequence`).
  final later = closed.where((p) => p.compareTo(period) > 0).firstOrNull;
  final String? preview = own == 'BEFORE_START'
      ? '${_label(period)} — до початку обліку'
      : last == null
      ? null
      : period.compareTo(_next(last)) > 0
      ? 'Місяці закриваються послідовно: спершу закрийте '
            '${_label(_next(last)).toLowerCase()}'
      : later != null && closed.contains(period)
      ? '${_label(period)} уже закрито, а пізніші місяці теж закриті: щоб '
            'перезакрити його, відкрийте ${_label(later).toLowerCase()}'
      : later != null
      ? '${_label(period)} передує вже закритим місяцям: щоб закрити його, '
            'спершу відкрийте ${_label(later).toLowerCase()}'
      : null;
  return [
    {'id': 'preview', 'enabled': preview == null, 'reason': ?preview},
    {
      'id': 'close',
      'enabled': plan['feasible'] == true,
      if (plan['feasible'] != true) 'reason': plan['blocked'],
    },
    {
      'id': 'reopen',
      'enabled': closed.contains(period),
      if (!closed.contains(period))
        'reason': '${_label(period)} не закрито: відкривати нічого',
    },
  ];
}

String _next(String period) {
  final y = int.parse(period.substring(0, 4));
  final m = int.parse(period.substring(5));
  return m == 12 ? '${y + 1}-01' : '$y-${(m + 1).toString().padLeft(2, '0')}';
}

const _monthNames = [
  'Січень', 'Лютий', 'Березень', 'Квітень', 'Травень', 'Червень', //
  'Липень', 'Серпень', 'Вересень', 'Жовтень', 'Листопад', 'Грудень',
];

String _label(String period) =>
    '${_monthNames[int.parse(period.substring(5)) - 1]} ${period.substring(0, 4)}';

/// The fake server's plan (`closing.plan.get`) for a fixture: the open months
/// up to [period] are closed in order, and a month «потребує перезакриття» or
/// the last closed one is re-closed; with [goal] `REOPEN`, the month and the
/// later closed ones are reopened. [reasonNeeded] marks an opening of a year
/// with filed statements. The real rules are the server's
/// (`engine closing/plan.rs`); the fake gives the plans the tests need.
JsonMap fakePlan(
  JsonMap status,
  String period, {
  String goal = 'CLOSE',
  String? reasonNeeded,
}) {
  final months = _fixtureMonths(status);
  final own = months[period] ?? 'OPEN';
  final closed = [
    for (final e in months.entries)
      if (e.value == 'CLOSED' || e.value == 'NEEDS_RECLOSE') e.key,
  ];
  final steps = <JsonMap>[];
  String? blocked;
  if (goal == 'REOPEN') {
    if (closed.contains(period)) {
      steps.add({
        'kind': 'OPEN',
        'period': period,
        'label': 'Відкрити ${_label(period).toLowerCase()}',
        'reopens': [
          for (final p in closed)
            if (p.compareTo(period) >= 0) p,
        ],
        'reasonNeeded': ?reasonNeeded,
      });
    } else {
      blocked = '${_label(period)} не закрито: відкривати нічого';
    }
  } else if (own == 'BEFORE_START') {
    blocked = '${_label(period)} — до початку обліку';
  } else if (own == 'NEEDS_RECLOSE') {
    steps.add({
      'kind': 'RECLOSE',
      'period': period,
      'label': 'Перезакрити ${_label(period).toLowerCase()}',
    });
  } else if (own == 'CLOSED') {
    blocked = period == closed.lastOrNull
        ? '${_label(period)} уже закрито, і дані місяця після закриття не '
              'змінювались: закривати його ще раз не потрібно'
        : '${_label(period)} уже закрито, а пізніші місяці теж закриті';
  } else {
    for (final e in months.entries) {
      if (e.key.compareTo(period) <= 0 && e.value == 'OPEN') {
        steps.add({
          'kind': 'CLOSE',
          'period': e.key,
          'label': 'Закрити ${_label(e.key).toLowerCase()}',
        });
      }
    }
  }
  final n = steps.length;
  final reclose = steps.length == 1 && steps.single['kind'] == 'RECLOSE';
  return {
    'org': orgId,
    'period': period,
    'goal': goal,
    'steps': steps,
    'feasible': blocked == null && steps.isNotEmpty,
    'blocked': ?blocked,
    'label': goal == 'REOPEN'
        ? (n == 1 && (steps.single['reopens'] as List).length > 1
              ? 'Відкрити ${counted((steps.single['reopens'] as List).length, 'місяць', 'місяці', 'місяців')}'
              : 'Відкрити місяць')
        : n > 1
        ? 'Закрити ${counted(n, 'місяць', 'місяці', 'місяців')}'
        : reclose
        ? 'Перезакрити місяць'
        : 'Закрити місяць',
    'text': n > 1
        ? 'Місяці закриваються послідовно, по одному: '
              '${steps.map((s) => _label(s['period'] as String)).join(', ')}.'
        : '',
    'code': [
      '$goal:$period:$n',
      for (final s in steps) '${(s['kind'] as String)[0]}${s['period']}',
    ].join(';'),
  };
}

/// The steps that the fake's `closing.month.close` of a period ran (its
/// response with `steps`, as a test gives it), by period. The fake's
/// `closing.month.get` returns them after the closing, because the server
/// answers with the month only and keeps its steps in the month.
final _ranSteps = Expando<Map<String, JsonMap>>('ranSteps');

/// The fake server's `closing.plan.step`: it runs the first step of the code
/// through the fake's own `closing.month.close` / `closing.month.reopen` (so a
/// test sets what they return and sees their calls) and returns the rest of the
/// code as the next step. The month of the response is the month only: its
/// steps go to the fake's `closing.month.get` ([_ranSteps]).
Future<JsonMap> fakePlanStep(FakeRpc rpc, JsonMap params) async {
  final parts = (params['code'] as String).split(';');
  final head = parts.first;
  final steps = parts.skip(1).toList();
  if (steps.isEmpty) throw StateError('порожній план');
  final first = steps.first;
  final kind = switch (first[0]) {
    'O' => 'OPEN',
    'R' => 'RECLOSE',
    _ => 'CLOSE',
  };
  final period = first.substring(1);
  final step = {'kind': kind, 'period': period, 'label': _label(period)};
  final rest = steps.skip(1).toList();
  final total = int.tryParse(head.split(':').last) ?? steps.length;
  JsonMap? month;
  JsonMap? reopened;
  if (kind == 'OPEN') {
    reopened = asJsonMap(
      await rpc.call('closing.month.reopen', {
        'org': params['org'],
        'period': period,
        'reason': ?params['reason'],
      }),
    );
  } else {
    final run = asJsonMap(
      await rpc.call('closing.month.close', {
        'org': params['org'],
        'period': period,
        'lock': params['lock'] ?? true,
      }),
    );
    final closed = run['closed'] != false;
    (_ranSteps[rpc] ??= {})[period] = {
      'steps': run['steps'] ?? const <Object?>[],
      'failed': !closed,
      if (closed) 'status': 'CLOSED',
    };
    month = {
      for (final e in run.entries)
        if (e.key != 'steps' && e.key != 'preview') e.key: e.value,
      'period': period,
      'status': closed ? 'CLOSED' : 'OPEN',
    };
  }
  final failed = month != null && month['closed'] == false;
  final next = failed || rest.isEmpty ? null : rest.first;
  return {
    'org': params['org'],
    'period': params['period'],
    'step': step,
    'month': ?month,
    'reopened': ?reopened,
    'done': total - rest.length,
    'total': total,
    if (next != null) ...{
      'next': {
        'kind': next[0] == 'O'
            ? 'OPEN'
            : (next[0] == 'R' ? 'RECLOSE' : 'CLOSE'),
        'period': next.substring(1),
        'label': _label(next.substring(1)),
      },
      'code': [head, ...rest].join(';'),
    },
  };
}

/// The fake server of «Закриття». [today] replaces the business date of
/// `system.info.get` (2026-03-20): a month that has not begun on it cannot be
/// closed, so the tests closing later months move it.
FakeRpc closingRpc({JsonMap? status, String? today, String? reasonNeeded}) {
  final rpc = standardRpc()
    ..onValue('meta.closingSteps', closingStepsMeta)
    ..onValue('doc.get', invoiceJson(status: 'POSTED'));
  if (today != null) {
    rpc.onValue('system.info.get', {
      'version': '0.1.0',
      'dbPath': 'demo.db',
      'modules': [
        {'code': 'engine', 'label': 'Ядро'},
        {'code': 'trade', 'label': 'Продаж і закупівля'},
      ],
      'today': today,
    });
  }
  final s = status ?? statusMarchOpen();
  rpc.on(
    'closing.month.list',
    (p) => {
      ...p['year'] == 2026
          ? compactStatus(s)
          : <String, Object?>{'months': <Object?>[]},
      'processors': yearProcessors,
    },
  );
  rpc.on(
    'closing.plan.get',
    (p) => fakePlan(
      s,
      p['period'] as String,
      goal: p['goal'] as String? ?? 'CLOSE',
      reasonNeeded: reasonNeeded,
    ),
  );
  rpc.on('closing.plan.step', (p) => fakePlanStep(rpc, p));
  rpc.on('closing.month.get', (p) {
    final period = p['period'] as String;
    final months = (s['months'] as List<Object?>).whereType<JsonMap>();
    final month = period.startsWith('2026-')
        ? months.where((m) => m['period'] == period).firstOrNull
        : null;
    return monthDetail({
      ...month ?? monthJson(period, 'OPEN'),
      ...?_ranSteps[rpc]?[period],
    });
  });
  return rpc;
}

/// `closing.impact.start` of the demo trading ТОВ after the price of an October
/// receipt was raised by 2,00 × 500 л after the closing: 281 grows by 1 000,00,
/// 632 does too, the closing steps give the same result and the VAT declaration
/// does not change; November changes too.
JsonMap impactJson({
  String from = '2026-10',
  bool unchanged = false,
  bool failed = false,
  List<JsonMap>? steps,
  Object? vat = const <JsonMap>[],
  bool laterChanges = true,
  List<JsonMap> reasons = const [],
}) => {
  'org': orgId,
  'from': from,
  'to': '2026-11',
  'upToDate': false,
  'months': [
    {
      'period': from,
      'label': 'Жовтень 2026',
      'status': 'NEEDS_RECLOSE',
      'reasons': reasons,
      'baseline': 'CLOSING',
      'failed': failed,
      'error': failed
          ? 'Жовтень 2026 не закрито: крок «Перевірка собівартості» — помилка'
          : null,
      'diagnostics': [
        if (failed)
          {
            'severity': 'ERROR',
            'code': 'negative_stock',
            'message': 'Від\'ємний залишок олії на 31.10.2026',
          },
      ],
      'steps': steps ?? const <JsonMap>[],
      'trialBalance': unchanged || failed
          ? const <JsonMap>[]
          : [
              {
                'account': '281',
                'account\$': 'Товари на складі',
                'before': {
                  'turnDr': '120000.00',
                  'turnCr': '80000.00',
                  'balance': '243482.00',
                },
                'after': {
                  'turnDr': '121000.00',
                  'turnCr': '80000.00',
                  'balance': '244482.00',
                },
                'delta': {
                  'turnDr': '1000.00',
                  'turnCr': '0.00',
                  'balance': '1000.00',
                },
              },
              {
                'account': '632',
                'account\$': 'Розрахунки з іноземними постачальниками',
                'before': {
                  'turnDr': '0.00',
                  'turnCr': '40000.00',
                  'balance': '-40000.00',
                },
                'after': {
                  'turnDr': '0.00',
                  'turnCr': '41000.00',
                  'balance': '-41000.00',
                },
                'delta': {
                  'turnDr': '0.00',
                  'turnCr': '1000.00',
                  'balance': '-1000.00',
                },
              },
            ],
      'vat': vat,
      'unchanged': unchanged,
    },
    {
      'period': '2026-11',
      'label': 'Листопад 2026',
      'status': 'CLOSED',
      'baseline': 'CLOSING',
      'failed': false,
      'error': null,
      'diagnostics': const <JsonMap>[],
      'steps': const <JsonMap>[],
      'trialBalance': const <JsonMap>[],
      'vat': const <JsonMap>[],
      'unchanged': !laterChanges,
    },
  ],
};

/// `meta.reports` with the reports of the menu «Звіти» of «Закриття» of
/// the modules closing and statements, besides those of the engine.
FakeRpc withClosingReports(FakeRpc rpc) => rpc
  ..onValue('meta.reports', [
    ...reportsMeta,
    for (final (code, module, label) in [
      ('closing.journal', 'closing', 'Журнал закриття місяця'),
      ('statements.balance_sheet', 'statements', 'Баланс'),
      (
        'statements.income_statement',
        'statements',
        'Звіт про фінансові результати',
      ),
    ])
      {
        'code': code,
        'label': label,
        'module': module,
        'params': [
          {'name': 'org', 'label': 'Організація', 'kind': 'STRING'},
          {'name': 'from', 'label': 'З', 'kind': 'DATE'},
          {'name': 'to', 'label': 'По', 'kind': 'DATE'},
        ],
      },
  ]);
