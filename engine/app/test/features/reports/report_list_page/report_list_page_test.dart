import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_logic.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'report_list_page_harness.dart';

List<JsonMap> get _reports => [
  ...reportsMeta,
  {
    'code': 'production_cost',
    'label': 'Собівартість продукції',
    'module': 'production',
  },
  {'code': 'own_report', 'label': 'Власний звіт', 'module': 'custom'},
];

Map<String, Object?> _item(String code, {bool visible = true}) => {
  'kind': 'REPORT',
  'code': code,
  'label': code,
  'visible': visible,
};

/// A trading ТОВ: «Звітність» and «Склад» are used, «Виробництво» is not.
FakeRpc _rpc() => standardRpc()
  ..onValue('system.info.get', {
    'version': '0.1.0',
    'modules': [
      {
        'code': 'engine',
        'label': 'Ядро',
        'reportGroup': 'Бухгалтерський облік',
      },
      {
        'code': 'production',
        'label': 'Виробництво',
        'reportGroup': 'Виробництво',
      },
      // No group declared: the module label.
      {'code': 'custom', 'label': 'Власний модуль'},
    ],
    'today': '2026-03-20',
  })
  ..onValue('meta.reports', _reports)
  ..onValue('meta.sections', [
    {
      'code': 'reporting',
      'label': 'Звітність',
      'order': 10,
      'groups': [
        {
          'code': 'reports',
          'label': 'Звіти',
          'items': [
            _item('trial_balance'),
            _item('account_card'),
            _item('own_report'),
          ],
        },
      ],
    },
    {
      'code': 'inventory',
      'label': 'Склад',
      'order': 20,
      'groups': [
        {
          'code': 'reports',
          'label': 'Звіти',
          'items': [_item('inventory.stock_balance')],
        },
      ],
    },
    {
      'code': 'production',
      'label': 'Виробництво',
      'order': 30,
      'visible': false,
      'groups': [
        {
          'code': 'reports',
          'label': 'Звіти',
          'items': [_item('production_cost')],
        },
      ],
    },
  ]);

void main() {
  testWidgets('the groups are the ones the modules declare in '
      'system.info.get, never a code', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/reports');
    final list = app.harness(ReportListPageHarness.kind);
    await list.showAll.toggle();
    final groups = {
      for (final (i, label) in list.rowLabels.indexed) label: list.rowGroups[i],
    };
    expect(groups['Оборотно-сальдова відомість'], 'Бухгалтерський облік');
    expect(groups['Собівартість продукції'], 'Виробництво');
    expect(groups['Власний звіт'], 'Власний модуль');
    // The modules of the fixtures that this server does not list fall into the
    // catch-all group.
    expect(groups.values.toSet(), {
      'Бухгалтерський облік',
      'Виробництво',
      'Власний модуль',
      'Інші',
    });
  });

  test('«Головна книга» opens for the year of the working period', () {
    final meta = ReportMeta.fromJson({
      'code': 'general_ledger',
      'params': [
        {'name': 'from', 'kind': 'DATE'},
        {'name': 'to', 'kind': 'DATE'},
      ],
    });
    final p = defaultReportParams(meta, period: Period.parse('2025-03'));
    expect(p['from'], '2025-01-01');
    expect(p['to'], '2025-12-31');
  });

  testWidgets('reports of unused modules are hidden until «Показати всі»', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/reports');
    final list = app.harness(ReportListPageHarness.kind);
    expect(app.screen, hidesText('Собівартість продукції'));
    expect(app.screen, showsText('Власний звіт'));
    expect(app.screen, showsText('Власний модуль'));
    expect(app.screen, hidesText('custom'));

    final showAll = list.showAll;
    expect(showAll, showsText('Показати всі (+1)'));
    await showAll.toggle();
    expect(app.screen, showsText('Собівартість продукції'));
    expect(app.screen, showsText('Виробництво', times: null));
    expect(app.screen, hidesText('production'));
  });

  testWidgets('a favourite report of an unused module stays visible', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports',
      store: const {
        'session.period': '2026-03',
        'reports.favourites': '["production_cost"]',
      },
    );
    expect(app.screen, showsText('Собівартість продукції'));
  });

  testWidgets(
    'a star goes to the base and stays after a logout and a login (another browser); Ctrl+F from the table goes to the search',
    (tester) async {
      final prefs = <String, Object?>{};
      FakeRpc rpc() => _rpc()
        ..on('ui.prefs.get', (_) => {'values': prefs})
        ..on('ui.prefs.set', (p) {
          prefs.addAll(asJsonMap(p['values']));
          return {'values': prefs};
        });
      var app = await pumpApp(tester, rpc(), location: '/reports');
      var list = app.harness(ReportListPageHarness.kind);
      await list.toggleStar('trial_balance');
      expect(prefs['favoriteReports'], ['trial_balance']);

      await list.search('карт');
      // ↓ in the search field moves into the table.
      await list.searchField.focus();
      await list.press(LogicalKeyboardKey.arrowDown);
      expect(list.table.hasFocus, isTrue);
      await list.first(DsFindScopeHarness.kind).find();
      expect(list.searchField.hasFocus, isTrue);
      expect(list.searchField.allSelected, isTrue);

      // After a restart with an empty browser, the favourite comes from the
      // database.
      app = await pumpApp(tester, rpc(), location: '/reports');
      list = app.harness(ReportListPageHarness.kind);
      expect(list.onlyFavourites, showsText('Обране (1)'));
      expect(list.rowLabels.first, 'Оборотно-сальдова відомість');
    },
  );
}
