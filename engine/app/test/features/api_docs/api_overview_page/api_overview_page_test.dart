// The overview of «Опис API» on the real answer of `api.overview`: what
// the system is, the modules and namespaces, the errors, the recipes,
// «Зберегти openrpc.json», the keys and the window sizes.
import 'dart:convert';

import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';
import 'api_overview_page_harness.dart';

void main() {
  testWidgets('what the system is: the transport, where to start, the '
      'concepts and the conventions', (tester) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(tester, rpc: rpc);
    final page = app.harness(ApiOverviewPageHarness.kind);
    expect(page.frame.title, 'Опис API');
    expect(page.frame.subtitle, 'virno 0.10.0 · JSON-RPC 2.0, OpenRPC 1.4.1');
    expect(page.tabs.labels, [
      'Про систему',
      'Модулі й простори (48)',
      'Помилки (14)',
      'Рецепти (18)',
      'Специфікація (JSON)',
    ]);
    expect(page.fact('Виклики'), 'POST /rpc');
    expect(page.fact('Вхід'), startsWith('Authorization: Bearer <token>'));
    expect(page.fact('Відбиток опису'), apiFixture('api.overview')['apiHash']);
    expect(
      page.card('З чого почати'),
      showsText('api.search {query} — методи, документи, довідники, звіти'),
    );
    expect(page.card('Поняття'), showsText('Проведення'));
    expect(
      page.card('Поняття'),
      showsTextContaining('Проводки Дт/Кт і рухи регістрів'),
    );
    expect(page.card('Домовленості'), showsText('decimals'));
    // The codes used in the model of a method, each with its meaning.
    expect(page.card('Домовленості'), showsText('x-irreversible'));
    expect(page.card('Домовленості'), showsText('x-kind'));
    // The overview never reads the whole document.
    expect(rpc.count('rpc.discover'), 0);
  });

  testWidgets('modules and namespaces: a sortable list; Enter opens, Esc '
      'returns to the same row', (tester) async {
    final app = await pumpApiDocs(tester);
    // Puts every column in view: the font of the tests is wider than the font
    // of the program, and the columns are as wide as their values.
    await resizeWindow(tester, const Size(2560, 1440));
    var page = app.harness(ApiOverviewPageHarness.kind);
    await page.tabs.select('Модулі й простори (48)');
    // There is no «Вид» column: a namespace is identified by its code
    // (`doc.*`).
    expect(page.places.columns, [
      'Код',
      'Назва',
      'Що в ньому',
      'Методів',
      'Модуль',
    ]);
    expect(page.places.rowCount, 48);
    // A module: its name, and apart what it does (by the column: a table
    // wider than its place shows the name first).
    final engine = page.places.row(0);
    expect(
      {for (final c in page.places.columns) c: engine.cell(c).text},
      {
        'Код': 'engine',
        'Назва': 'Ядро',
        'Що в ньому':
            'Довідники, документи, проведення, план рахунків, звіти ГК',
        'Модуль': 'engine',
        'Методів': '110',
      },
    );
    // A namespace has its name only.
    expect(page.places.rowWithText('doc.*').cell('Що в ньому').text, '');
    expect(page.places.rowWithText('doc.*').cell('Назва').text, isNotEmpty);
    // Sorted by the number of methods: the smallest first, as numbers.
    await page.places.sortBy('Методів');
    expect(page.places.columnTexts('Методів').first, '1');
    await page.places.sortBy('Методів');
    expect(page.places.columnTexts('Код').first, 'engine');

    await page.places.rowWithText('doc.*').select();
    await page.places.openSelected();
    expect(app.location, '/api-docs/module/ns.doc');
    await app.screen.keys.escape();
    expect(app.location, '/api-docs');
    page = app.harness(ApiOverviewPageHarness.kind);
    expect(
      page.places.row(page.places.selectedPosition).cell('Код').text,
      'doc.*',
    );
  });

  testWidgets('?effect=NONE: the modules, said to be for a token «Лише '
      'читання»; a module opens on the methods that only read', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs?effect=NONE');
    final page = app.harness(ApiOverviewPageHarness.kind);
    expect(page.tabs.selectedLabel, 'Модулі й простори (48)');
    expect(page, showsTextContaining('Токен «Лише читання» дозволяє методи'));
    expect(page.places.hasFocus, isTrue);
    await page.places.rowWithText('vat').select();
    await page.places.openSelected();
    expect(app.location, '/api-docs/module/vat?effect=NONE');
  });

  testWidgets('errors: what to do next; Enter opens the data of the error', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester);
    final page = app.harness(ApiOverviewPageHarness.kind);
    await page.tabs.select('Помилки (14)');
    final validation = page.errors.rowWithText('VALIDATION');
    expect(validation.cell('Код').text, '1001');
    expect(
      validation.cell('Що робити далі').text,
      'Виправте поля з data.messages (pointer) і повторіть',
    );
    await validation.select();
    await page.errors.openSelected();
    expect(app.location, '/api-docs/schema/error%3AVALIDATION');
  });

  testWidgets('recipes: Enter opens one, «Усі рецепти» the list', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester);
    var page = app.harness(ApiOverviewPageHarness.kind);
    await page.tabs.select('Рецепти (18)');
    expect(page.guides.columnTexts('Рецепт'), contains('close_month'));
    // The recipes that only read are marked: an agent with a read-only
    // token can follow them.
    expect(
      page.guides.rowWithText('getting_started').cell('Доступ').text,
      'лише читає',
    );
    expect(
      page.guides.rowWithText('close_month').cell('Доступ').text,
      'записує',
    );
    await page.guides.rowWithText('close_month').select();
    await page.guides.openSelected();
    expect(app.location, '/api-docs/guides/close_month');
    await app.screen.keys.escape();
    page = app.harness(ApiOverviewPageHarness.kind);
    await page.allGuidesButton.tap();
    expect(app.location, '/api-docs/guides');
  });

  testWidgets('Ctrl+S saves openrpc.json: the whole document of '
      'rpc.discover, UTF-8 without a byte order mark', (tester) async {
    final saved = <SavedFile>[];
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(tester, rpc: rpc, saved: saved);
    final page = app.harness(ApiOverviewPageHarness.kind);
    expect(page.saveButton.label, 'Зберегти openrpc.json');
    expect(page.saveButton.tooltip, contains('(Ctrl+S)'));
    await page.save();
    expect(rpc.count('rpc.discover'), 1);
    expect(saved.single.name, 'openrpc.json');
    expect(saved.single.mimeType, 'application/json');
    expect(saved.single.bytes.first, isNot(0xEF));
    expect(jsonDecode(utf8.decode(saved.single.bytes)), openRpcDocument);
    expect(app.screen.snack.message, 'Файл збережено: openrpc.json');
    // The button does the same.
    await page.saveButton.tap();
    expect(saved, hasLength(2));
  });

  testWidgets('keys: the text scrolls, Alt+PgDn goes through the tabs with '
      'the keyboard', (tester) async {
    final app = await pumpApiDocs(tester);
    final page = app.harness(ApiOverviewPageHarness.kind);
    final first = page.card('Поняття').rect.top;
    await page.keys.pageDown();
    expect(page.card('Поняття').rect.top, lessThan(first));
    await page.keys.home();
    expect(page.card('Поняття').rect.top, first);

    // Switching tabs from the keyboard moves the keyboard too, to the first
    // control of the tab (the rule of every tabbed screen); Tab then goes into
    // the list.
    await page.tabs.tabBar.next();
    expect(page.tabs.selectedLabel, 'Модулі й простори (48)');
    await page.keys.tab();
    expect(page.places.hasFocus, isTrue);
    await page.keys.arrowDown();
    expect(page.places.selectedPosition, 1);
    await page.keys.enter();
    expect(app.location, '/api-docs/module/print');
  });

  testWidgets('an overview that failed to load: the error, «Повторити», '
      'Esc still leaves', (tester) async {
    final rpc = apiDocsRpc();
    final ok = rpc.handlerOf('api.overview')!;
    rpc.onError(
      'api.overview',
      const RpcException(code: -32603, message: 'Внутрішня помилка'),
    );
    final app = await pumpApiDocs(tester, rpc: rpc);
    final page = app.harness(ApiOverviewPageHarness.kind);
    expect(page, showsTextContaining('Внутрішня помилка', times: null));
    rpc.on('api.overview', ok);
    await page.first(ErrorPanelHarness.kind).retry();
    expect(page.fact('Виклики'), 'POST /rpc');
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(tester);
      await resizeWindow(tester, size);
      final page = app.harness(ApiOverviewPageHarness.kind);
      final sheet = app.shell.pageRect;
      // The cards take the width of the page, to its right gutter.
      final card = page.card('Поняття').rect;
      expect(card.right, closeTo(sheet.right - DsPage.gutter, 1));
      await page.tabs.select('Модулі й простори (48)');
      // The list lies on its sheet at the margins of the page.
      expect(page.places.rect.right, sheet.right - DsPage.gutter);
      expect(page.places.rect.bottom, sheet.bottom - DsPage.gutter);
      expect(tester.takeException(), isNull);
    });
  }

  // A module name and every header can be read in full without a mouse:
  // «Методів» stays clear of the «Таблиця / Картки» switch in its corner.
  for (final size in [...windowSizes, WindowSize.phone]) {
    testWidgets('${size.width.toInt()}×${size.height.toInt()}: the headers '
        'and the names of the modules in «Модулі й простори» are whole', (
      tester,
    ) async {
      final app = await pumpApiDocs(tester);
      await resizeWindow(tester, size);
      final page = app.harness(ApiOverviewPageHarness.kind);
      await page.tabs.select('Модулі й простори (48)');
      // A phone shows cards, without a header: the name is the title of
      // a card.
      if (!page.places.showsCards) {
        for (final header in page.places.columns) {
          expect(textIsCut(page.places, header), isFalse, reason: header);
        }
      }
      final modules = [
        for (final m in apiFixture('api.overview')['modules']! as List)
          (m as Map<String, Object?>)['label']! as String,
      ];
      var seen = 0;
      for (var p = 0; p < page.places.rowsShown; p++) {
        final name = page.places.row(p).cell('Назва').text;
        if (!modules.contains(name)) continue;
        seen++;
        expect(textIsCut(page.places.row(p), name), isFalse, reason: name);
      }
      expect(seen, greaterThan(5));
      expect(tester.takeException(), isNull);
    });
  }
}
