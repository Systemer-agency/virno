// Tests the «Опис API» search opened by its address.
import 'package:flutter_test/flutter_test.dart';

import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import 'api_search_page_harness.dart';

void main() {
  testWidgets('an address with a query shows what was found; Enter in the '
      'search goes to the list', (tester) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location:
          '/api-docs/search?q=%D0%BD%D0%B0%D0%BA%D0%BB%D0%B0%D0%B4%D0%BD%D0%B0',
    );
    final page = app.harness(ApiSearchPageHarness.kind);
    expect(page.frame.searchField.text, 'накладна');
    expect(page.frame.searchHasFocus, isTrue);
    expect(page.frame.title, 'Пошук: накладна');
    // Only the kinds the screen has a page for: the places of the interface the
    // search also finds are opened by their target, not here.
    expect(rpc.lastParams('api.search'), {
      'query': 'накладна',
      'limit': 50,
      'kinds': [
        'METHOD',
        'DOCUMENT_TYPE',
        'CATALOG_TYPE',
        'REPORT',
        'REGFORM',
        'GUIDE',
        'CALC_RULE',
      ],
    });
    expect(page.frame.results.rowCount, 14);
    expect(page.frame.results.columns, [
      'Вид',
      'Назва',
      'Що відкрити',
      'Параметри',
      'Модуль',
      'Збіг',
    ]);
    expect(
      page.frame.searchSummary,
      'Знайдено: 14 · шукали за словами: накладна',
    );
    expect(
      page.frame.searchHint.message,
      startsWith('Пошук іде за описом API'),
    );
    await page.frame.searchField.commit();
    expect(page.frame.results.hasFocus, isTrue);
    await page.keys.end();
    await page.keys.enter();
    expect(app.location, '/api-docs/guides/taxes_due');
  });

  testWidgets('the answer of a server before the search by the words of an '
      'accountant: no words, no hint, no params', (tester) async {
    final answer = apiFixture('api.search');
    final rpc = apiDocsRpc()
      ..onValue('api.search', {
        'apiHash': answer['apiHash'],
        'items': [
          for (final item in answer['items']! as List<Object?>)
            {...item! as Map<String, Object?>}..remove('params'),
        ],
        'total': answer['total'],
      });
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/search?q=${Uri.encodeComponent('накладна')}',
    );
    final page = app.harness(ApiSearchPageHarness.kind);
    expect(page.frame.results.rowCount, 14);
    expect(page.frame.searchSummary, 'Знайдено: 14');
    expect(page.frame.hasSearchHint, isFalse);
    expect(
      page.frame.results
          .rowWithText('report:vat.control')
          .cell('Параметри')
          .text,
      '',
    );
  });

  testWidgets('a kind this version does not know and a place of the '
      'interface are rows without a page; an optional param of a report ends '
      'with «?»', (tester) async {
    final rpc = apiDocsRpc()
      ..onValue('api.search', {
        'apiHash': 'sha256:0',
        'words': ['продажі'],
        'items': [
          {
            'kind': 'REPORT',
            'ref': 'report:trade.sales_gross_profit',
            'label': 'Валовий прибуток від продажів',
            'module': 'trade',
            'params': ['org', 'from', 'to', 'counterparty?'],
            'matched': 1,
            'score': 30,
          },
          {
            'kind': 'SOMETHING_NEW',
            'ref': 'new:thing',
            'label': 'Щось нове',
            'module': 'engine',
            'matched': 1,
            'score': 10,
          },
          // A server (or another caller's response) that returns the places of
          // the interface although the screen did not ask for them.
          for (final (kind, ref, target) in [
            ('SECTION', 'section:sales', {'kind': 'SECTION', 'code': 'sales'}),
            (
              'PROCESSOR',
              'processor:vat.registry',
              {'kind': 'PROCESSOR', 'code': 'vat.registry'},
            ),
            (
              'SETTING',
              'policy:vat.method',
              {'kind': 'SETTINGS', 'tab': 'ACCOUNTING', 'option': 'vat.method'},
            ),
            ('HELP_PAGE', 'help:sales', {'kind': 'HELP_PAGE', 'page': 'sales'}),
          ])
            {
              'kind': kind,
              'ref': ref,
              'label': 'Продажі',
              'module': 'engine',
              'matched': 1,
              'score': 10,
              'target': target,
            },
        ],
        'total': 6,
        'hint': 'Пошук іде за описом API',
      });
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/search?q=${Uri.encodeComponent('продажі')}',
    );
    final page = app.harness(ApiSearchPageHarness.kind);
    final results = page.frame.results;
    expect(results.rowCount, 6);
    expect(results.columnTexts('Вид'), [
      'Звіт',
      'Інше',
      'Розділ меню',
      'Обробка',
      'Налаштування',
      'Сторінка довідки',
    ]);
    expect(results.cell(0, 'Параметри').text, 'org, from, to, counterparty?');
    expect(results.cell(1, 'Параметри').text, '');

    await page.frame.searchField.commit();
    await page.keys.arrowDown();
    for (var p = 1; p < 6; p++) {
      expect(results.selectedPosition, p);
      expect(page.frame.openButton.isEnabled, isFalse, reason: '$p');
      await page.keys.enter();
      expect(app.location, startsWith('/api-docs/search'), reason: '$p');
      await page.keys.arrowDown();
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('without a query: what can be searched for, the keyboard in '
      'the search', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/search');
    final page = app.harness(ApiSearchPageHarness.kind);
    expect(page.frame.title, 'Пошук');
    expect(page.hint.message, startsWith('Наберіть слова'));
    expect(page.frame.searchHasFocus, isTrue);
    await page.frame.search('накладна');
    expect(page.frame.isSearching, isTrue);
    expect(page.frame.results.rowCount, 14);
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(
        tester,
        location:
            '/api-docs/search?q=%D0%BD%D0%B0%D0%BA%D0%BB%D0%B0%D0%B4%D0%BD',
      );
      await resizeWindow(tester, size);
      final results = app.harness(ApiSearchPageHarness.kind).frame.results;
      final sheet = app.shell.pageRect;
      // The list lies on its sheet at the margins of the page.
      expect(results.rect.right, sheet.right - DsPage.gutter);
      expect(results.rect.bottom, sheet.bottom - DsPage.gutter);
      expect(tester.takeException(), isNull);
    });
  }
}
