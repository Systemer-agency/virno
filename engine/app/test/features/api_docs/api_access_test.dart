// Tests «Опис API» as the user who reads it may use it (the view of `api.*` for
// the caller): who is asking and which sections are hidden, the methods of a
// module the user may not call with the reason, a module that is not shown at
// all, and a method, an action of a type, a recipe and a search hit marked «вам
// недоступний»; the answers are kept by their `etag`.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/artifacts.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import 'api_docs_fixtures.dart';
import 'api_guide_page/api_guide_page_harness.dart';
import 'api_guides_page/api_guides_page_harness.dart';
import 'api_method_page/api_method_page_harness.dart';
import 'api_module_page/api_module_page_harness.dart';
import 'api_overview_page/api_overview_page_harness.dart';
import 'api_schema_page/api_schema_page_harness.dart';
import 'api_search_page/api_search_page_harness.dart';

void main() {
  testWidgets('the overview says who reads it and which sections are '
      'hidden', (tester) async {
    final app = await pumpApiDocs(tester, rpc: callerRpc());
    final page = app.harness(ApiOverviewPageHarness.kind);
    final card = page.card('Ваш доступ');
    expect(card, showsText('Jane Doe'));
    expect(card, showsText('Казначей (банк і каса)'));
    expect(card, showsText('сеанс користувача'));
    expect(card, showsText('Кадри, ПДВ'));
  });

  testWidgets('the overview of the build without a caller has no «Ваш '
      'доступ»', (tester) async {
    final app = await pumpApiDocs(tester);
    final page = app.harness(ApiOverviewPageHarness.kind);
    expect(page, hidesText('Ваш доступ'));
  });

  testWidgets('a module: the refused methods are listed, marked «вам '
      'недоступний» with the reason; the filter shows only them', (
    tester,
  ) async {
    final app = await pumpApiDocs(
      tester,
      rpc: callerRpc(),
      location: '/api-docs/module/vat',
    );
    final page = app.harness(ApiModulePageHarness.kind);
    expect(page.tabs.labels.first, 'Методи (18)');
    expect(page.methods.rowCount, 18);
    expect(page.refusedBanner.message, startsWith('Вам доступно 16 з 18'));
    expect(page.marksOf('vat.dataTable.set'), ['вам недоступний']);
    expect(
      page.marksSay('vat.dataTable.set', 'Вам недоступно: $callerReason'),
      isTrue,
    );
    expect(page.marksOf('vat.dataTable.get'), isEmpty);
    await page.effectFilter.choose('Недоступні вам');
    expect(page.methodNames.toSet(), {
      'vat.dataTable.set',
      'vat.taxInvoice.generate',
    });
  });

  testWidgets('a module the person does not see: the reason, not an empty '
      'page', (tester) async {
    final app = await pumpApiDocs(
      tester,
      rpc: callerRpc(),
      location: '/api-docs/module/payroll',
    );
    final page = app.harness(ApiModulePageHarness.kind);
    expect(
      page.unavailableBanner.message,
      startsWith('Вам недоступно: «Зарплата і кадри» вам недоступний'),
    );
  });

  testWidgets('a method the person may not call: the mark and the refusal '
      'the call would give', (tester) async {
    final app = await pumpApiDocs(
      tester,
      rpc: callerRpc(),
      location: '/api-docs/method/doc.post',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    expect(page.marks, contains('вам недоступний'));
    expect(page.unavailableBanner.message, 'Вам недоступно: $callerReason');
  });

  testWidgets('a method the person may call has no mark', (tester) async {
    final app = await pumpApiDocs(
      tester,
      rpc: callerRpc(),
      location: '/api-docs/method/closing.month.close',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    expect(page.marks, isNot(contains('вам недоступний')));
    expect(page.isUnavailable, isFalse);
  });

  testWidgets('a type: the actions the person may and may not do', (
    tester,
  ) async {
    final app = await pumpApiDocs(
      tester,
      rpc: callerRpc(),
      location: '/api-docs/schema/doc:trade.sales_invoice',
    );
    final page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.unavailableBanner.message, 'Вам недоступно: «Провести».');
    expect(page.unavailableBanner.details, [callerReason]);
    expect(page, showsText('Переглянути'));
  });

  testWidgets('recipes: one not available in the list; its page names the '
      'step', (tester) async {
    final app = await pumpApiDocs(
      tester,
      rpc: callerRpc(),
      location: '/api-docs/guides',
    );
    final list = app.harness(ApiGuidesPageHarness.kind);
    expect(list.table.columnTexts('Доступ').first, 'вам недоступний');

    await app.typeAddress('/api-docs/guides/close_month');
    final page = app.harness(ApiGuidePageHarness.kind);
    expect(
      page.unavailableBanner.message,
      'Вам недоступно: Крок «Закрити місяць» (closing.month.close): '
      '$callerReason',
    );
    expect(page.frame.subtitle, endsWith('вам недоступний'));
  });

  testWidgets('search: a hit the person may not use is marked', (tester) async {
    final app = await pumpApiDocs(
      tester,
      rpc: callerRpc(),
      location: '/api-docs/search?q=${Uri.encodeComponent('накладна')}',
    );
    final page = app.harness(ApiSearchPageHarness.kind);
    expect(
      page.frame.results.columnTexts('Назва').first,
      endsWith(' · вам недоступний'),
    );
  });

  testWidgets('the answers are kept by their etag: a second visit gets '
      '«not modified»', (tester) async {
    final rpc = callerRpc();
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/module/vat',
    );
    expect(rpc.lastParams('api.module')['ifNoneMatch'], noEtag);
    final module = rpc.handlerOf('api.module')!;
    final answer = await module(const {'code': 'vat', 'detail': 'FULL'});
    await app.typeAddress('/api-docs');
    await app.typeAddress('/api-docs/module/vat');
    expect(rpc.lastParams('api.module')['ifNoneMatch'], FakeRpc.etagOf(answer));
    final page = app.harness(ApiModulePageHarness.kind);
    expect(page.marksOf('vat.dataTable.set'), ['вам недоступний']);
  });
}
