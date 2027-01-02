// The recipes of «Опис API» on the real answer of `api.guide`.
import 'package:flutter_test/flutter_test.dart';

import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import 'api_guides_page_harness.dart';

void main() {
  testWidgets('every recipe with its module and steps; sorted by a click; '
      'Enter opens the recipe, Esc returns', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/guides');
    var page = app.harness(ApiGuidesPageHarness.kind);
    expect(page.frame.title, 'Рецепти');
    expect(page.table.columns, [
      'Завдання',
      'Рецепт',
      'Модуль',
      'Кроків',
      'Доступ',
    ]);
    expect(page.table.rowCount, 27);
    expect(page.table.hasFocus, isTrue);
    final closing = page.table.rowWithText('close_month');
    expect(closing.cellTexts, [
      'Закрити місяць',
      'close_month',
      'engine',
      '5',
      'записує',
    ]);
    // A read-only recipe: an agent with a READ token can follow it.
    expect(
      page.table.rowWithText('receivables_payables').cell('Доступ').text,
      'лише читає',
    );
    // The contents keep «Рецепти» under the cursor.
    final nav = page.frame.nav;
    expect(nav.row(nav.selectedPosition).cellTexts.first, 'Рецепти');

    await page.table.sortBy('Кроків');
    expect(page.table.columnTexts('Кроків').first, '3');
    await page.table.rowWithText('close_month').select();
    await page.keys.enter();
    expect(app.location, '/api-docs/guides/close_month');
    await app.screen.keys.escape();
    expect(app.location, '/api-docs/guides');
    page = app.harness(ApiGuidesPageHarness.kind);
    expect(
      page.table.row(page.table.selectedPosition).cell('Рецепт').text,
      'close_month',
    );
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(tester, location: '/api-docs/guides');
      await resizeWindow(tester, size);
      final table = app.harness(ApiGuidesPageHarness.kind).table;
      final sheet = app.shell.pageRect;
      // The list lies on its sheet at the margins of the page.
      expect(table.rect.right, sheet.right - DsPage.gutter);
      expect(table.rect.bottom, sheet.bottom - DsPage.gutter);
      expect(tester.takeException(), isNull);
    });
  }
}
