// Checks «Перевірка собівартості»: the stored cost of goods against a full
// recalculation, the differences with their documents, and the full
// recalculation. It is a page of the shell, not a dialog (the rule for
// processor screens): it opens from «Закриття періоду» or from «Склад», and «←»
// and Esc go back there.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/inventory/inventory_routes.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../closing/closing_fixtures.dart';
import '../../closing/closing_page/closing_page_harness.dart';
import 'costing_check_page_harness.dart';

/// One difference in the sale [invoiceId] until [fixed] says otherwise.
FakeRpc _withDiff(bool Function() fixed) => closingRpc()
  ..on(
    'inventory.costing.check',
    (_) => fixed()
        ? {'ok': true, 'diffs': <Object?>[]}
        : {
            'ok': false,
            'diffs': [
              {
                'kind': 'cost',
                'docId': invoiceId,
                'document': 'Реалізація РН-000012',
                'lineNo': 1,
                'date': '2026-03-15',
                'warehouse': warehouseId,
                r'warehouse$': 'Основний склад',
                'item': itemChairId,
                r'item$': 'Стілець офісний',
                'actual': {'qty': '2.000', 'amount': '300.00'},
                'expected': {'qty': '2.000', 'amount': '310.00'},
                'message': 'Собівартість списання 300,00 замість 310,00',
              },
            ],
          },
  );

void main() {
  testWidgets('«Перевірити собівартість»: no differences', (tester) async {
    final rpc = closingRpc()
      ..onValue('inventory.costing.check', {'ok': true, 'diffs': <Object?>[]});
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final page = await app.harness(ClosingPageHarness.kind).openCostingCheck();
    expect(rpc.lastParams('inventory.costing.check'), {'org': orgId});
    expect(page.ok, isShown);
    // No table takes the keyboard focus, so the page's keys work immediately,
    // without a click.
    await page.keys.refresh();
    expect(rpc.count('inventory.costing.check'), 2);
  });

  testWidgets('differences are a table, the full recalculation fixes them; '
      'Ctrl+Shift+F5 checks again', (tester) async {
    var fixed = false;
    final rpc = _withDiff(() => fixed)
      ..on('inventory.costing.recalculate', (_) {
        fixed = true;
        return {'keys': 4, 'changedEntries': 1};
      });
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final page = await app.harness(ClosingPageHarness.kind).openCostingCheck();
    expect(page.diffCount.value, 'Знайдено розбіжностей: 1');
    expect(page.diffs.rowCount, 1);
    expect(page.diffs.row(0).cellTexts, [
      '15.03.2026',
      'Реалізація РН-000012',
      'Стілець офісний',
      'Основний склад',
      'Собівартість списання 300,00 замість 310,00',
    ]);

    // Ctrl+Shift+F5 runs «Перевірити ще раз» from the table.
    await page.keys.refresh();
    expect(rpc.count('inventory.costing.check'), 2);
    expect(page.diffs.rowCount, 1);

    await page.recalculate();
    expect(rpc.lastParams('inventory.costing.recalculate'), {'org': orgId});
    expect(
      page.recalcSummary.value,
      contains('позицій (склад × товар) — 4, переписано записів — 1'),
    );
    expect(page.ok, isShown);
    expect(rpc.count('inventory.costing.check'), 3);

    fixed = false;
    expect(page.recheckButton.label, contains('Перевірити ще раз'));
    await page.recheck();
    expect(rpc.count('inventory.costing.check'), 4);
    expect(page.diffs.rowCount, 1);
  });

  testWidgets('Enter on a difference opens its document over the page; '
      'back from it the check runs again', (tester) async {
    final rpc = _withDiff(() => false);
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final page = await app.harness(ClosingPageHarness.kind).openCostingCheck();
    expect(rpc.count('inventory.costing.check'), 1);
    await page.diffs.row(0).open();
    expect(app.location, '/documents/$invoiceId');
    await app.screen.keys.escape();
    expect(app.location, InventoryRoutes.costingCheck);
    expect(rpc.count('inventory.costing.check'), 2);
  });

  group('a page of the shell', () {
    testWidgets('from «Закриття періоду»: the side menu stays, no dialog; '
        '«←» goes back to the same month', (tester) async {
      final rpc = closingRpc()
        ..onValue('inventory.costing.check', {
          'ok': true,
          'diffs': <Object?>[],
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/closing?period=2026-03',
      );
      final page = await app
          .harness(ClosingPageHarness.kind)
          .openCostingCheck();
      expect(app.location, InventoryRoutes.costingCheck);
      expect(app.shell.sideMenuBesidePage, isTrue);
      expect(app.shell.sideNavigation.selected, 'closing');
      expect(app.screen.has(AppDialogHarness.kind), isFalse);
      await page.backButton.tap();
      expect(app.location, '/closing?period=2026-03');
      expect(app.screen.has(CostingCheckPageHarness.kind), isFalse);
    });

    testWidgets('opened directly (a link, a reload): «←» goes to the page of '
        '«Склад»', (tester) async {
      final rpc = standardRpc()
        ..onValue('inventory.costing.check', {
          'ok': true,
          'diffs': <Object?>[],
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: InventoryRoutes.costingCheck,
      );
      final page = app.screen.first(CostingCheckPageHarness.kind);
      expect(page.ok, isShown);
      await page.keys.escape();
      expect(app.location, AppRoutes.section('inventory'));
    });
  });
}
