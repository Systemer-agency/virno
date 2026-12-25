// Checks that the processors of a section open the page their module draws (the
// slot processorScreen; a page of the shell) or, if there is none, the generic
// `ProcessorPage`; the page of a section names no module.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../assets/depreciation_preview_page/depreciation_preview_page_harness.dart';
import '../../inventory/costing_check_page/costing_check_page_harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

List<ClientModule> _without(String code) => [
  for (final m in clientModules)
    if (m.code != code) m,
];

JsonMap _processor(String code, String label, {String? method}) => {
  'kind': 'PROCESSOR',
  'code': code,
  'label': label,
  'method': ?method,
};

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.sections', [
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
            _processor(
              'inventory.costing.check',
              'Перевірка собівартості',
              method: 'inventory.costing.check',
            ),
            _processor(
              'inventory.costing.recalculate',
              'Перерахунок собівартості',
              method: 'inventory.costing.recalculate',
            ),
            _processor(
              'assets.depreciation.preview',
              'Розрахунок амортизації',
              method: 'assets.depreciation.preview',
            ),
            _processor('stock.screen', 'Екран без методу'),
          ],
        },
      ],
    },
  ])
  ..onValue('inventory.costing.check', {'ok': true, 'diffs': <Object?>[]})
  ..onValue('assets.depreciation.preview', {
    'period': '2026-03',
    'rows': <Object?>[],
    'totals': {'accounting': '0.00', 'tax': '0.00'},
    'diagnostics': <Object?>[],
  });

void main() {
  testWidgets(
    'the processors of inventory and assets open their pages over the section; Esc comes back',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/section/stock');
      await app.shell.openSectionIndex();
      await app.shell.sectionItem('processor', 'inventory.costing.check').tap();
      expect(app.location, '/inventory/costing-check');
      expect(app.screen.has(CostingCheckPageHarness.kind), isTrue);
      expect(app.screen.has(AppDialogHarness.kind), isFalse);
      expect(rpc.lastParams('inventory.costing.check'), {'org': orgId});
      await app.screen.keys.escape();
      expect(app.location, '/section/stock');

      // The same page offers the full recalculation.
      await app.shell.openSectionIndex();
      await app.shell
          .sectionItem('processor', 'inventory.costing.recalculate')
          .tap();
      expect(app.screen.has(CostingCheckPageHarness.kind), isTrue);
      expect(rpc.count('inventory.costing.recalculate'), 0);
      await app.screen.keys.escape();

      // Opens the depreciation preview for the working period.
      await app.shell.openSectionIndex();
      await app.shell
          .sectionItem('processor', 'assets.depreciation.preview')
          .tap();
      expect(app.location, '/assets/depreciation');
      expect(app.screen.has(DepreciationPreviewPageHarness.kind), isTrue);
      expect(rpc.lastParams('assets.depreciation.preview'), {
        'org': orgId,
        'period': '2026-03',
      });
      await app.screen.keys.escape();
      expect(app.location, '/section/stock');
    },
  );

  testWidgets('without inventory its processor opens the generic page', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/section/stock',
      modules: _without('inventory'),
    );
    await app.shell.openSectionIndex();
    await app.shell.sectionItem('processor', 'inventory.costing.check').tap();
    expect(app.screen.has(CostingCheckPageHarness.kind), isFalse);
    expect(app.location, '/processor/stock/inventory.costing.check');
  });

  testWidgets('a processor without a screen and a method is not available', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/section/stock');
    await app.shell.openSectionIndex();
    await app.shell.sectionItem('processor', 'stock.screen').tap();
    expect(
      app.screen,
      showsText('Обробка «Екран без методу» недоступна в цій версії клієнта'),
    );
    expect(app.location, '/section/stock');
  });
}
