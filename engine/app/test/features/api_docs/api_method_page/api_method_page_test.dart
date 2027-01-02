// Tests the page of a method of «Опис API» on real `api.method` responses: what
// the method does, the trees of its params and result, the errors, the examples
// with «Скопіювати», the related methods, the keys and the window sizes.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import '../api_module_page/api_module_page_harness.dart';
import '../api_spec_view/api_spec_view_harness.dart';
import 'api_method_page_harness.dart';

void main() {
  testWidgets('what the method does: the kind, the effect, the marks and '
      'the facts (doc.post)', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/doc.post',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    expect(page.frame.title, 'doc.post');
    expect(page.frame.subtitle, 'Проведення (перепроведення) документа');
    expect(page.tabs.labels, [
      'Опис',
      'Параметри (1)',
      'Результат',
      'Помилки (6)',
      'Приклади (4)',
      'Пов\'язані (13)',
      'Специфікація (JSON)',
    ]);
    expect(page.marks, ['команда', 'записує проводки']);
    expect(
      page.fact('Вид'),
      'Коротка зміна даних: відповідь — квитанція (x-receipt).',
    );
    // Only a query has a speed.
    expect(page, hidesText('Швидкість'));
    expect(page.fact('Модуль'), 'engine');
    expect(page.fact('Простір методів'), 'doc.*');
    expect(page.fact('Для кого'), 'для всіх');
    expect(page.fact('Стабільність'), 'стабільний');
    expect(page.fact('Запис у журналі змін'), 'document');
    // The contents show the namespace of the method.
    final nav = page.frame.nav;
    expect(nav.row(nav.selectedPosition).cellTexts, contains('doc.*'));
  });

  testWidgets('opened from its module, the contents move to the module', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final module = app.harness(ApiModulePageHarness.kind);
    await module.methods.rowWithText('vat.erpnStatus.list').select();
    await module.keys.enter();
    expect(app.location, '/api-docs/method/vat.erpnStatus.list');
    final nav = app.harness(ApiMethodPageHarness.kind).frame.nav;
    expect(nav.row(nav.selectedPosition).cell('Код').text, 'vat');
  });

  testWidgets('a query says its kind and its speed; a method that returns '
      'an unsaved document says it only in its description', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/trade.basis.fill',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    expect(page.marks, ['запит', 'швидко', 'лише читає']);
    expect(page, showsTooltip('Швидко за будь-якого обсягу даних.'));
    expect(page.fact('Вид'), 'Лише читає, нічого не змінює.');
    expect(page.fact('Швидкість'), 'Швидко за будь-якого обсягу даних.');
    expect(
      page.fact('Що робить з базою'),
      'Нічого не зберігає: виконується й з токеном агента «Лише читання».',
    );
  });

  testWidgets('a method a person confirms, with a preview '
      'and recipes (closing.month.close)', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/closing.month.close',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    // Closing a month is undone by reopening it: a question, not irreversible.
    expect(page.marks, ['команда', 'записує проводки', 'за згодою людини']);
    expect(
      page.confirmBanner.message,
      'Перед викликом агент питає людину: «Закрити місяць: '
      'буде проведено закриття і встановлено дату заборони змін».',
    );
    await page.tabs.select('Пов\'язані (8)');
    expect(
      [
        for (var i = 0; i < page.related.rowCount; i++)
          page.related.row(i).cellTexts.take(2).join(' → '),
      ],
      [
        'Далі → closing.month.get',
        'Зворотна дія → closing.month.reopen',
        'Перегляд без запису → closing.month.preview',
        'Рецепт → close_month',
        'Рецепт → correct_closed_month',
        'Та сама сутність → closing.month.list',
        'Та сама сутність → closing.impact.start',
        'Та сама сутність → closing.year.close',
      ],
    );
    await page.related.rowWithText('close_month').select();
    await page.related.openSelected();
    expect(app.location, '/api-docs/guides/close_month');
  });

  testWidgets('the params: a tree with required, the type and the rules in '
      'words', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/closing.month.close',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    await page.tabs.select('Параметри (3)');
    final params = page.params;
    expect(params.names, ['org', 'period', 'lock']);
    expect(params.marksOf('org'), ['обов\'язкове']);
    expect(params.row('org'), showsText('Організація'));
    expect(
      params.row('org'),
      showsTextContaining('перевірка: обов\'язкове; ідентифікатор (UUID)'),
    );
    expect(params.row('period'), showsText('Period'));
    expect(params.marksOf('lock'), isEmpty);
    expect(params.row('lock'), showsTextContaining('типово: true'));
  });

  testWidgets('the result: the fields of the shared schema, opened in '
      'place; a table description of a result', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/doc.post',
    );
    var page = app.harness(ApiMethodPageHarness.kind);
    await page.tabs.select('Результат');
    expect(page.result.names.first, 'result');
    expect(page.result.row('result'), showsText('Document'));
    expect(
      page.result.paths,
      containsAll(['result.id', 'result.status', 'result.header']),
    );
    final status = page.result.row('result.status');
    expect(status, showsTextContaining('DRAFT — Чернетка'));
    expect(status, showsTextContaining('POSTED — Проведено'));

    await app.screen.keys.escape();
    app.router.go('/api-docs/method/vat.erpnStatus.list');
    await app.screen.settle();
    page = app.harness(ApiMethodPageHarness.kind);
    expect(page.marks, [
      'запит',
      'довго на великих даних',
      'лише читає',
      'бета',
    ]);
    await page.tabs.select('Результат');
    // The rows of the list and the table the result describes.
    expect(page.result.row('result'), showsText('array<VatErpnStatusLine>'));
    expect(
      page.result,
      showsText('Податкові накладні й розрахунки коригування'),
    );
  });

  testWidgets('the errors: what happened and what to do next; Enter opens '
      'the data of the error', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/doc.post',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    await page.tabs.select('Помилки (6)');
    expect(page.errors.columnTexts('Випадок'), [
      'VALIDATION',
      'PERIOD_LOCKED',
      'INSUFFICIENT_STOCK',
      'NOT_FOUND',
      'BUSINESS',
      'INTEGRITY',
    ]);
    final locked = page.errors.rowWithText('PERIOD_LOCKED');
    expect(locked.cell('Код').text, '1002');
    expect(locked.cell('Що сталося').text, 'Період закрито');
    expect(
      locked.cell('Що робити далі').text,
      'Період закрито (data.lockDate): не змінюйте, спитайте людину',
    );
    await page.errors.rowWithText('VALIDATION').select();
    await page.errors.openSelected();
    expect(app.location, '/api-docs/schema/error%3AVALIDATION');
  });

  testWidgets('the examples: a call as JSON-RPC, Ctrl+C copies the request, '
      'Ctrl+Shift+C the answer', (tester) async {
    final copied = captureClipboard(tester);
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/doc.post',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    await page.tabs.select('Приклади (4)');
    expect(page.examples.columnTexts('Чим закінчився'), [
      'успішно',
      'помилка 1004',
      'помилка 1002',
      'помилка 1001',
    ]);
    // The first example: a successful call.
    final request = jsonDecode(page.request) as Map;
    expect(request['jsonrpc'], '2.0');
    expect(request['method'], 'doc.post');
    expect((request['params'] as Map).keys, ['id']);
    expect((jsonDecode(page.answer) as Map).keys, contains('result'));

    await page.examples.focus();
    await page.keys.arrowDown();
    final failed = jsonDecode(page.answer) as Map;
    expect((failed['error'] as Map)['code'], 1004);
    await page.copyRequest();
    expect(copied.single, page.request);
    expect(app.screen.snack.message, 'Запит скопійовано');
    await page.copyAnswer();
    expect(copied.last, page.answer);
    // The buttons do the same.
    await page.button(const Key('api-example-copy-answer')).tap();
    expect(copied, hasLength(3));
  });

  testWidgets('a method whose answer holds no example (policy.set): the tab '
      'counts them all, the second request brings them, «Специфікація (JSON)» '
      'shows the usual answer', (tester) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/method/policy.set',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    // One successful call and two refusals, though the answer has none.
    expect(page.tabs.labels, contains('Приклади (3)'));
    await page.tabs.select('Приклади (3)');
    expect(page.examples.columnTexts('Чим закінчився'), [
      'успішно',
      'помилка 1002',
      'помилка 1001',
    ]);
    expect(page.examples.columnTexts('Виклик').first, startsWith('Зміна'));
    expect(page.separateExamples, isShown);
    expect(page.separateExamples.text, contains('exampleFrom'));
    // The chain of `examplesOmitted.next`: 0, then 1, then 2.
    expect(
      [
        for (final p in rpc.paramsOf('api.method'))
          if (p['exampleFrom'] != null) p['exampleFrom'],
      ],
      [0, 1, 2],
    );
    final request = jsonDecode(page.request) as Map;
    expect(request['method'], 'policy.set');

    // The spec is the usual call, without exampleFrom.
    await page.tabs.select('Специфікація (JSON)');
    final spec = app.harness(ApiSpecViewHarness.kind);
    expect(spec.callLine, contains('api.method {"name": "policy.set"}'));
  });

  testWidgets('the examples of an answer that holds them all come without a '
      'second request', (tester) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/method/doc.post',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    await page.tabs.select('Приклади (4)');
    expect(page.separateExamples, isNotShown);
    expect(
      rpc.paramsOf('api.method').where((p) => p['exampleFrom'] != null),
      isEmpty,
    );
  });

  testWidgets('related: before, after, the reverse; Enter opens, Esc '
      'returns', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/doc.post',
    );
    var page = app.harness(ApiMethodPageHarness.kind);
    await page.tabs.select('Пов\'язані (13)');
    expect(page.related.row(0).cellTexts, [
      'Перед цим',
      'doc.save',
      'Запис документа',
    ]);
    expect(page.related.row(1).cellTexts.take(2), [
      'Далі',
      'doc.movements.get',
    ]);
    expect(page.related.row(2).cellTexts.take(2), [
      'Зворотна дія',
      'doc.unpost',
    ]);
    await page.related.select(2);
    await page.related.openSelected();
    expect(app.location, '/api-docs/method/doc.unpost');
    await app.screen.keys.escape();
    expect(app.location, '/api-docs/method/doc.post');
    page = app.harness(ApiMethodPageHarness.kind);
    expect(page.tabs.selectedLabel, 'Пов\'язані (13)');
    expect(page.related.selectedPosition, 2);
  });

  testWidgets('keys: the tabs by Alt+PgDn, the tree by arrows, Ctrl+C the '
      'path of a field', (tester) async {
    final copied = captureClipboard(tester);
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/doc.post',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    await page.tabs.tabBar.next();
    expect(page.tabs.selectedLabel, 'Параметри (1)');
    expect(page.params.hasFocus, isTrue);
    await page.tabs.tabBar.next();
    expect(page.result.hasFocus, isTrue);
    await page.keys.arrowDown();
    expect(page.result.currentPath, 'result.id');
    await page.result.copyPath();
    expect(copied, ['result.id']);
    expect(app.screen.snack.message, 'Скопійовано: result.id');
  });

  testWidgets('an unknown method: the answer of the server; Esc leaves', (
    tester,
  ) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/method/doc.nope',
    );
    final page = app.harness(ApiMethodPageHarness.kind);
    expect(page.frame.title, 'doc.nope');
    expect(page.loadError.message, contains('Метод «doc.nope» не знайдено'));
    await page.frame.back();
    expect(app.location, '/api-docs');
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(
        tester,
        location: '/api-docs/method/doc.post',
      );
      await resizeWindow(tester, size);
      final page = app.harness(ApiMethodPageHarness.kind);
      final sheet = app.shell.pageRect;
      await page.tabs.select('Результат');
      expect(page.result.rect.right, sheet.right);
      expect(page.result.rect.bottom, sheet.bottom);
      await page.tabs.select('Приклади (4)');
      expect(page.examples.rect.right, sheet.right);
      await page.tabs.select('Помилки (6)');
      // The list lies on its sheet at the margins of the page.
      expect(page.errors.rect.bottom, sheet.bottom - DsPage.gutter);
      expect(tester.takeException(), isNull);
    });
  }
}
