// The before/after probe of the split of the client into modules: the screens
// that had the modules taken out of their code (the dashboard, «Закриття
// періоду», the page of a section) show the same semantics identifiers and
// texts in the same order and send the same calls to the server as before the
// split. The record `module_screens_probe.json` is written by this very test
// and was first made on the code before the split (`PROBE_UPDATE=1` writes it
// anew); the test compares the screens with it line by line.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/dashboard/dashboard_data.dart';

import '../../features/closing/closing_fixtures.dart';
import '../../features/closing/closing_page/closing_page_harness.dart';
import '../../features/dashboard/dashboard_page/dashboard_page_harness.dart';
import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

const _file = 'test/core/modules/module_screens_probe.json';

/// The record of the screens: scenario → step → lines.
final _record = <String, Object?>{};

/// What a screen shows and what the client asked the server since the
/// last step: the semantics identifiers in tree order, the texts, the
/// calls (method and parameters).
List<String> _snapshot(TestApp app, FakeRpc rpc) {
  final lines = [
    for (final id in app.screen.semanticsIds) 'id $id',
    for (final t in app.screen.texts) 'text ${_zoneless(t)}',
    for (final c in rpc.calls) 'call ${c.method} ${jsonEncode(c.params)}',
  ];
  rpc.clearCalls();
  return lines;
}

/// A time the client shows in local time («Виконано» of a closing step) is
/// replaced, so the record is the same in every time zone.
String _zoneless(String text) => text.replaceAll(
  RegExp(r'\b\d{2}\.\d{2}\.\d{4} \d{2}:\d{2}\b'),
  'ДД.ММ.РРРР ГГ:ХХ',
);

void _step(String scenario, String step, List<String> lines) {
  final s = (_record[scenario] ??= <String, Object?>{}) as Map;
  s[step] = lines;
}

/// The server of the dashboard: one open tax invoice, the key balances,
/// the lock of the period; the processors of «Закриття» as the server
/// names them.
FakeRpc _server() {
  final rpc = withProcessors(closingRpc())
    ..on('doc.list', (_) => {'items': <Object?>[], 'total': 0})
    ..onValue('period.lock.get', {'org': orgId, 'lockDate': '2026-02-28'})
    ..onValue('vat.deadline.list', [
      {
        'docId': invoiceId,
        'number': 'ПН-0012',
        'deadline': '2026-03-31',
        'status': 'NOT_SUBMITTED',
      },
    ])
    ..on(
      'report.run',
      (p) => {
        'title': 'Оборотно-сальдова відомість',
        'rows': <Object?>[],
        'totals': {'closeDr': '100.00', 'closeCr': '0.00'},
      },
    )
    // What the trial balances of 100,00 Дт each would give (00 has no row: no
    // balance).
    ..on(
      'report.keyBalance.list',
      (p) => {
        ...keyBalancesOf(p['date'], money: '200.00'),
        'accounts': [
          for (final a in ['30', '31', '36', '63', '681', '371'])
            {'account': a, 'debit': '100.00', 'credit': '0.00'},
        ],
      },
    )
    ..onValue('assets.depreciation.preview', {
      'period': '2026-03',
      'rows': <Object?>[],
      'totals': {'accounting': '0.00', 'tax': '0.00'},
      'diagnostics': <Object?>[],
    })
    ..onValue('inventory.costing.check', {'ok': true, 'diffs': <Object?>[]})
    // The reports of the menu «Звіти» of «Закриття» of the modules closing and
    // statements, besides those of the engine.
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
    ])
    ..onValue('fop.status.get', {
      'date': '2026-03-31',
      'payer': true,
      'system': 'SINGLE',
      'group': 3,
      'rate': 'WITHOUT_VAT',
      'vatPayer': false,
      'label': 'платник єдиного податку 3 групи, ставка 5 %',
      'limit': {
        'group': 3,
        'limit': '9336000.00',
        'income': '6200000.00',
        'remaining': '3136000.00',
        'share': '66.41',
      },
    })
    ..onValue('fop.calendar.get', [
      {
        'due': '2026-04-20',
        'kind': 'esv',
        'label': 'ЄСВ за себе',
        'period': 'I квартал 2026',
        'tax': 'esv_self',
        'accrued': '5707.02',
        'paid': '0.00',
        'balance': '5707.02',
        'status': 'DUE',
      },
    ]);
  return rpc;
}

/// The processors of the steps and of the year, as mod-assets and
/// mod-inventory declare them (`processors` of `closing.month.get` and
/// `closing.month.list`, `meta.closingSteps`).
FakeRpc withProcessors(FakeRpc rpc) {
  const step = {
    'assets.depreciation': ['assets.depreciation.preview'],
  };
  JsonMap withStep(JsonMap s) => {...s, 'processors': ?step[s['code']]};
  final list = rpc.handlerOf('closing.month.list')!;
  final month = rpc.handlerOf('closing.month.get')!;
  final meta = rpc.handlerOf('meta.closingSteps')!;
  return rpc
    ..on(
      'closing.month.list',
      (p) async => {
        ...asJsonMap(await list(p)),
        'processors': ['inventory.costing.check'],
      },
    )
    ..on('closing.month.get', (p) async {
      final m = asJsonMap(await month(p));
      return {
        ...m,
        'steps': [
          for (final s in (m['steps'] as List<Object?>? ?? const []))
            withStep(asJsonMap(s)),
        ],
      };
    })
    ..on(
      'meta.closingSteps',
      (p) async => [
        for (final s in await meta(p) as List<Object?>) withStep(asJsonMap(s)),
      ],
    );
}

const _fopStore = {'session.period': '2026-03', 'session.organization': org2Id};

/// A ФОП on the single tax of the 3rd group (the second organization).
FakeRpc _fopServer() {
  final rpc = _server();
  final orgs = rpc.handlerOf('catalog.list')!;
  return rpc..on('catalog.list', (p) async {
    if (p['type'] != 'organization') return orgs(p);
    return page([
      {
        'id': org2Id,
        'code': '0002',
        'name': 'ФОП Петренко',
        'isGroup': false,
        'deletionMark': false,
        'data': {
          'kind': 'FOP',
          'edrpou': '1234567890',
          'taxSystem': 'SINGLE_3',
          'vatPayer': false,
        },
      },
    ]);
  });
}

/// A section with the processors of modules and a generic one.
const _sections = [
  {
    'code': 'main',
    'label': 'Головне',
    'icon': 'home',
    'order': 10,
    'groups': <Object?>[],
  },
  {
    'code': 'stock',
    'label': 'Склад',
    'icon': 'inventory',
    'order': 30,
    'groups': [
      {
        'code': 'processors',
        'label': 'Обробки',
        'items': [
          {
            'kind': 'PROCESSOR',
            'code': 'inventory.costing.check',
            'label': 'Перевірка собівартості',
            'method': 'inventory.costing.check',
          },
          {
            'kind': 'PROCESSOR',
            'code': 'assets.depreciation.preview',
            'label': 'Розрахунок амортизації',
            'method': 'assets.depreciation.preview',
          },
          {
            'kind': 'PROCESSOR',
            'code': 'stock.revaluation',
            'label': 'Переоцінка',
            'method': 'stock.revaluation.run',
          },
        ],
      },
    ],
  },
];

void main() {
  final update = Platform.environment['PROBE_UPDATE'] == '1';
  final expected = update
      ? const <String, Object?>{}
      : asJsonMap(jsonDecode(File(_file).readAsStringSync()));

  tearDownAll(() {
    if (update) {
      File(_file).writeAsStringSync(
        '${const JsonEncoder.withIndent(' ').convert(_record)}\n',
      );
    }
  });

  /// Checks that the lines of [scenario] / [step] match the record.
  void check(String scenario, String step, List<String> lines) {
    _step(scenario, step, lines);
    if (update) return;
    final want = asJsonMap(expected[scenario])[step];
    expect(lines, want, reason: '$scenario / $step');
  }

  testWidgets('the dashboard of a VAT payer, «Оновити» and a change of the '
      'closing', (tester) async {
    final rpc = _server();
    final app = await pumpApp(tester, rpc);
    check('dashboard-vat', 'wide', _snapshot(app, rpc));
    await app.harness(DashboardPageHarness.kind).refreshByKey();
    check('dashboard-vat', 'refresh', _snapshot(app, rpc));
    app.feed.push({'entity': 'CLOSING', 'id': '2026-03', 'action': 'CLOSED'});
    await tester.pumpAndSettle();
    await tester.pump(KeyBalancesNotifier.followDelay);
    await tester.pumpAndSettle();
    check('dashboard-vat', 'closing-change', _snapshot(app, rpc));
  });

  testWidgets('the dashboard of a ФОП, «Оновити» and a change of the '
      'closing', (tester) async {
    final rpc = _fopServer();
    final app = await pumpApp(tester, rpc, store: _fopStore);
    check('dashboard-fop', 'wide', _snapshot(app, rpc));
    await app.harness(DashboardPageHarness.kind).refreshByKey();
    check('dashboard-fop', 'refresh', _snapshot(app, rpc));
    app.feed.push({'entity': 'PERIOD', 'id': org2Id, 'action': 'LOCKED'});
    await tester.pumpAndSettle();
    await tester.pump(KeyBalancesNotifier.followDelay);
    await tester.pumpAndSettle();
    check('dashboard-fop', 'period-change', _snapshot(app, rpc));
  });

  testWidgets('«Закриття періоду»: the buttons, the reports, the '
      'processors of the year and of a step', (tester) async {
    final rpc = _server();
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = app.harness(ClosingPageHarness.kind);
    check('closing', 'page', _snapshot(app, rpc));
    final menu = await closing.openReports();
    check('closing', 'reports', _snapshot(app, rpc));
    await menu.keys.escape();
    await closing.selectStep('Нарахування амортизації');
    check('closing', 'depreciation-step', _snapshot(app, rpc));
    await closing.button(const Key('depreciation-preview-open')).tap();
    check('closing', 'depreciation-preview', _snapshot(app, rpc));
    await app.screen.keys.escape();
    await closing.openCostingCheck();
    check('closing', 'costing-check', _snapshot(app, rpc));
  });

  testWidgets('the processors of a section: the pages of modules and '
      'the generic page', (tester) async {
    final rpc = _server()..onValue('meta.sections', _sections);
    final app = await pumpApp(tester, rpc, location: '/section/stock');
    final shell = app.harness(AppShellHarness.kind);
    check('section', 'page', _snapshot(app, rpc));
    await shell.openSectionIndex();
    await shell.sectionItem('processor', 'inventory.costing.check').tap();
    check('section', 'costing-check', _snapshot(app, rpc));
    await app.screen.keys.escape();
    await shell.openSectionIndex();
    await shell.sectionItem('processor', 'assets.depreciation.preview').tap();
    check('section', 'depreciation-preview', _snapshot(app, rpc));
    await app.screen.keys.escape();
    await shell.openSectionIndex();
    await shell.sectionItem('processor', 'stock.revaluation').tap();
    check('section', 'generic', [app.location]);
  });
}
