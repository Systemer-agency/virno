// Tests the model of «Опис API»: the types of every module in the overview
// (`api.module` for each, in one batch), by kind.
import 'package:flutter_test/flutter_test.dart';

import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import 'api_model_page_harness.dart';

void main() {
  testWidgets('every kind of the model of every module, with counts', (
    tester,
  ) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/model',
    );
    final page = app.harness(ApiModelPageHarness.kind);
    expect(page.frame.title, 'Модель даних');
    expect(page.tabs.labels, [
      'Документи (110)',
      'Довідники (45)',
      'Звіти (105)',
      'Регламентовані форми (34)',
      'Регістри (41)',
    ]);
    // One answer per module of the overview, none in full.
    final modules = (apiFixture('api.overview')['modules']! as List).length;
    expect(rpc.count('api.module'), modules);
    expect(
      rpc.paramsOf('api.module').every((p) => !p.containsKey('detail')),
      isTrue,
    );
    final documents = page.list('documents').table;
    expect(documents.columns, [
      'Код',
      'Назва',
      'Проводиться',
      'Команди форми',
      'Модуль',
    ]);
    expect(documents.rowCount, 110);
    expect(documents.hasFocus, isTrue);
    expect(documents.row(0).cellTexts.take(2), [
      'opening_balance',
      'Введення залишків',
    ]);
  });

  testWidgets('sort by the module; Enter opens the schema of the type; the '
      'tab comes from the address', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/model?kind=reports',
    );
    final page = app.harness(ApiModelPageHarness.kind);
    expect(page.tabs.selectedLabel, 'Звіти (105)');
    final reports = page.list('reports').table;
    expect(reports.hasFocus, isTrue);
    await reports.sortBy('Модуль');
    expect(reports.columnTexts('Модуль').first, 'assets');
    await reports.sortBy('Модуль');
    await reports.sortBy('Модуль');
    await reports.rowWithText('trial_balance').select();
    await reports.openSelected();
    expect(app.location, '/api-docs/schema/report%3Atrial_balance');
    await app.screen.keys.escape();
    expect(app.location, '/api-docs/model?kind=reports');
  });

  testWidgets('registers are a list to read: no «Поля»', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/model?kind=registers',
    );
    final page = app.harness(ApiModelPageHarness.kind);
    final registers = page.list('registers');
    expect(registers.table.rowCount, 41);
    expect(registers.has(ActionButtonsHarness.kind), isFalse);
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(tester, location: '/api-docs/model');
      await resizeWindow(tester, size);
      final table = app
          .harness(ApiModelPageHarness.kind)
          .list('documents')
          .table;
      final sheet = app.shell.pageRect;
      // The list lies on its sheet at the margins of the page.
      expect(table.rect.right, sheet.right - DsPage.gutter);
      expect(table.rect.bottom, sheet.bottom - DsPage.gutter);
      expect(tester.takeException(), isNull);
    });
  }
}
