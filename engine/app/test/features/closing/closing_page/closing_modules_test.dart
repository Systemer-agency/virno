// Tests that «Закриття періоду» names no module: the processor buttons come
// from the server's `processors` and the processorScreen slot, the menu's
// reports and the profit tax regime from the closingPage slot. With the modules
// of `lib/modules.dart` the page shows what the probe
// test/core/modules/module_screens_probe_test.dart records; without a module
// its part is absent.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

/// The modules of `lib/modules.dart` without those of [code].
List<ClientModule> _without(String code) => [
  for (final m in clientModules)
    if (m.code != code) m,
];

void main() {
  testWidgets('the buttons and the reports of the modules, in their order', (
    tester,
  ) async {
    final rpc = withClosingReports(closingRpc());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.costingCheckButton, isShown);
    expect(closing.costingCheckButton.label, 'Перевірити собівартість');
    // The year processor comes before «Закрити рік».
    final ids = app.screen.semanticsIds;
    expect(
      ids.indexOf('action:costingCheck'),
      lessThan(ids.indexOf('action:closeYear')),
    );
    expect(closing.profitTaxRegimeButton, isShown);
    expect(
      closing.profitTaxRegimeButton.label,
      'Податок на прибуток: режим 2026',
    );
    final menu = await closing.openReports();
    expect(menu.labels, [
      'Журнал закриття',
      'Оборотно-сальдова відомість',
      'Баланс (форма 1-м)',
      'Звіт про фінансові результати (форма 2-м)',
    ]);
    await menu.entry('Журнал закриття').tap();
    expect(
      app.location,
      '/reports/closing.journal?from=2026-03-01&to=2026-03-31&run=1',
    );
  });

  testWidgets(
    '«Розрахунок за активами» stands next to the diagnostics of the step that names it; it is a page on the month of the step, «←» and Esc come back to the same step, read again',
    (tester) async {
      final rpc = closingRpc()
        ..onValue('assets.depreciation.preview', {
          'period': '2026-03',
          'rows': <Object?>[],
          'totals': {'accounting': '0.00', 'tax': '0.00'},
          'diagnostics': <Object?>[],
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/closing?period=2026-03',
      );
      final closing = app.harness(ClosingPageHarness.kind);
      // The first step with an error is selected: it names no processor.
      expect(closing.depreciationPreviewButton, isNotShown);
      await closing.selectStep('Нарахування амортизації');
      expect(closing.depreciationPreviewButton.label, 'Розрахунок за активами');
      final preview = await closing.openDepreciationPreview();
      expect(rpc.lastParams('assets.depreciation.preview'), {
        'org': orgId,
        'period': '2026-03',
      });
      // The month of the step is the working period of the page; the address is
      // the page alone (shell/month_of_address.dart).
      expect(app.location, '/assets/depreciation');
      expect(preview.title, 'Амортизація за березень 2026 (попередньо)');
      expect(app.screen.has(AppDialogHarness.kind), isFalse);
      expect(app.shell.sideNavigation.selected, 'closing');

      List<String> selectedStep() =>
          closing.steps.row(closing.steps.selectedPosition).cellTexts;
      // What was changed from the page (a card of an asset) may change the
      // steps, so the year is read again on the way back and the step stays
      // selected.
      var years = rpc.count('closing.month.list');
      await preview.backButton.tap();
      expect(app.location, '/closing?period=2026-03');
      expect(rpc.count('closing.month.list'), years + 1);
      expect(selectedStep(), contains('Нарахування амортизації'));
      expect(closing.depreciationPreviewButton, isShown);

      years = rpc.count('closing.month.list');
      await closing.openDepreciationPreview();
      await app.screen.keys.escape();
      expect(app.location, '/closing?period=2026-03');
      expect(rpc.count('closing.month.list'), years + 1);
      expect(selectedStep(), contains('Нарахування амортизації'));
    },
  );

  testWidgets('without inventory: no «Перевірити собівартість»', (
    tester,
  ) async {
    // A server whose menu has no `inventory.costing.check` processor either
    // (the menu of the demo databases has it, with a method; then the generic
    // page takes its place, as in the test below).
    final rpc = closingRpc()
      ..onValue('meta.sections', [
        {
          'code': 'closing',
          'label': 'Закриття',
          'icon': 'lock_clock',
          'order': 130,
          'groups': <Object?>[],
        },
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/closing?period=2026-03',
      modules: _without('inventory'),
    );
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.closeYearButton, isShown);
    expect(closing.costingCheckButton, isNotShown);
    // The menu has no processor with that code either, so nothing takes its
    // place.
    expect(
      closing.genericProcessorButton('inventory.costing.check'),
      isNotShown,
    );
  });

  testWidgets('without assets: no «Розрахунок за активами» at the step', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      closingRpc(),
      location: '/closing?period=2026-03',
      modules: _without('assets'),
    );
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.selectStep('Нарахування амортизації');
    expect(closing.diagnosticsTitle, isShown);
    expect(closing.depreciationPreviewButton, isNotShown);
    expect(closing.costingCheckButton, isShown);
  });

  testWidgets('without the module closing: no regime of the profit tax, no '
      'journal of the closing', (tester) async {
    final app = await pumpApp(
      tester,
      withClosingReports(closingRpc()),
      location: '/closing?period=2026-03',
      modules: _without('closing'),
    );
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.profitTaxRegimeButton, isNotShown);
    final menu = await closing.openReports();
    expect(menu.labels, [
      'Оборотно-сальдова відомість',
      'Баланс (форма 1-м)',
      'Звіт про фінансові результати (форма 2-м)',
    ]);
  });

  testWidgets('without statements: no financial statements in the menu', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      withClosingReports(closingRpc()),
      location: '/closing?period=2026-03',
      modules: _without('statements'),
    );
    final menu = await app.harness(ClosingPageHarness.kind).openReports();
    expect(menu.labels, ['Журнал закриття', 'Оборотно-сальдова відомість']);
  });

  testWidgets('a processor of the server no module draws opens the generic '
      'page, named as in the menu', (tester) async {
    final rpc = closingRpc()
      ..onValue('meta.sections', [
        {
          'code': 'closing',
          'label': 'Закриття періоду',
          'icon': 'lock',
          'order': 90,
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
              ],
            },
          ],
        },
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/closing?period=2026-03',
      modules: _without('inventory'),
    );
    final closing = app.harness(ClosingPageHarness.kind);
    final button = closing.genericProcessorButton('inventory.costing.check');
    expect(button.label, 'Перевірка собівартості');
    await button.tap();
    expect(app.location, '/processor/stock/inventory.costing.check');
    expect(rpc.count('inventory.costing.check'), 0);
  });
}
