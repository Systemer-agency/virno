// Checks that the «Звіти» list takes module-specific rows, buttons and keys
// from the `reportViewer` slot. With the modules of `lib/modules.dart` (none of
// them adds to the list) it lists only the ready reports, and module rows go
// where the list puts them, in module order. A report that opens only from
// another one (`drillOnly`) is never listed. The report builder in the list is
// tested in the package of the Enterprise edition.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'report_list_page_harness.dart';

const _store = {
  'session.period': '2026-03',
  'reports.favourites': '["account_card"]',
};

/// A module that adds a row before the ready reports, one after them and a
/// button of the bar.
ClientModule _module(String code) => ClientModule(
  code,
  label: code,
  contributes: [
    reportViewer.add(
      ReportExtension(
        list: ReportListPart(
          actions: (ctx) => [
            AppAction(
              id: 'open-$code',
              label: 'Відкрити $code',
              run: () async => null,
            ),
          ],
          leading: (ctx) => [
            ReportEntry(
              label: '$code: перед',
              group: code,
              code: '$code-before',
              location: '/reports/$code-before',
              icon: DsIcons.starred,
              editLocation: '/reports/$code-edit',
            ),
          ],
          trailing: (ctx) => [
            ReportEntry(
              label: '$code: після',
              group: code,
              code: '$code-after',
              location: '/reports/$code-after',
              icon: DsIcons.starred,
            ),
          ],
        ),
      ),
    ),
  ],
);

void main() {
  testWidgets('the open program: the ready reports only, no '
      '«Конструктор звітів», no variants of the builder', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, location: '/reports', store: _store);
    final list = app.harness(ReportListPageHarness.kind);
    expect(list.rowLabels, [
      'Картка рахунку',
      'Оборотно-сальдова відомість',
      'Залишки товарів',
    ]);
    expect(list.barLabels, ['Інші дії']);
    expect(rpc.count('report.variant.list'), 0);
  });

  testWidgets('the rows and buttons of modules in the order of the modules', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/reports',
      store: _store,
      modules: [_module('alpha'), _module('beta')],
    );
    final list = app.harness(ReportListPageHarness.kind);
    expect(list.rowLabels, [
      'Картка рахунку',
      'alpha: перед',
      'beta: перед',
      'Оборотно-сальдова відомість',
      'Залишки товарів',
      'alpha: після',
      'beta: після',
    ]);
    expect(list.barLabels, ['Відкрити alpha', 'Відкрити beta', 'Інші дії']);
    // The row's own key works; Del does nothing on a row that cannot be marked.
    await list.row('alpha: перед').select();
    await list.table.keys.deleteRow();
    expect(app.screen.dialogCount, 0);
    await list.table.keys.ctrlShift(LogicalKeyboardKey.keyE);
    expect(app.location, '/reports/alpha-edit');
  });

  testWidgets('a drill-only report is never listed, nor counted by «Показати '
      'всі»', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.reports', <JsonMap>[
        ...reportsMeta,
        {
          'code': 'document_movements',
          'label': 'Рухи документа',
          'module': 'engine',
          'drillOnly': true,
        },
      ])
      // The menu of every section (`all: true`, what the user may run) also has
      // «Склад», which the organization does not use.
      ..on(
        'meta.sections',
        (p) => [
          {
            'code': 'reporting',
            'label': 'Звітність',
            'order': 10,
            'groups': [
              {
                'code': 'reports',
                'label': 'Звіти',
                'items': [
                  for (final code in ['trial_balance', 'account_card'])
                    {'kind': 'REPORT', 'code': code, 'label': code},
                ],
              },
            ],
          },
          if (p['all'] == true)
            {
              'code': 'inventory',
              'label': 'Склад',
              'order': 20,
              'visible': false,
              'groups': [
                {
                  'code': 'reports',
                  'label': 'Звіти',
                  'items': [
                    {
                      'kind': 'REPORT',
                      'code': 'inventory.stock_balance',
                      'label': 'Залишки товарів',
                    },
                  ],
                },
              ],
            },
        ],
      );
    final app = await pumpApp(tester, rpc, location: '/reports');
    final list = app.harness(ReportListPageHarness.kind);
    expect(list.rowLabels, ['Картка рахунку', 'Оборотно-сальдова відомість']);
    // «Залишки товарів» is the only report that no section includes.
    expect(list.showAll, showsText('Показати всі (+1)'));
    await list.showAll.toggle();
    expect(list.rowLabels, [
      'Картка рахунку',
      'Оборотно-сальдова відомість',
      'Залишки товарів',
    ]);
    expect(app.screen, hidesText('Рухи документа'));
  });

  // A report the user may not run is in no section menu
  // (`meta.sections {all: true}`), so it is not listed, and «Показати всі» does
  // not bring it back.
  testWidgets('a report the user may not run is not listed, nor counted by '
      '«Показати всі»', (tester) async {
    final rpc = standardRpc()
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
                for (final code in ['trial_balance', 'account_card'])
                  {'kind': 'REPORT', 'code': code, 'label': code},
              ],
            },
          ],
        },
      ]);
    final app = await pumpApp(tester, rpc, location: '/reports');
    final list = app.harness(ReportListPageHarness.kind);
    expect(list.rowLabels, ['Картка рахунку', 'Оборотно-сальдова відомість']);
    expect(list.showAll, isNotShown);
    expect(app.screen, hidesText('Залишки товарів'));
  });
}
