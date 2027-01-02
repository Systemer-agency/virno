// A recipe of «Опис API» on the real answer of `api.guide {topic}`: the
// steps, the step under the cursor, the norms, the keys.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import 'api_guide_page_harness.dart';

const _guide = '/api-docs/guides/close_month';

void main() {
  testWidgets('the steps in order; the step under the cursor with its '
      'params, what to keep and what to expect', (tester) async {
    final app = await pumpApiDocs(tester, location: _guide);
    final page = app.harness(ApiGuidePageHarness.kind);
    expect(page.frame.title, 'Закрити місяць');
    expect(
      page.frame.subtitle,
      'Рецепт close_month · модуль engine · 5 кроків · записує',
    );
    expect(page.tabs.labels, [
      'Кроки (5)',
      'Про рецепт',
      'Специфікація (JSON)',
    ]);
    expect(page.steps.columnTexts('Виклик'), [
      'catalog.list',
      'payroll.calculate',
      'closing.month.preview',
      'closing.month.close',
      'period.lock.get',
    ]);
    expect(page.steps.hasFocus, isTrue);
    // The first step: what it keeps for the next ones.
    expect(page, showsText('Крок 1. Організація'));
    expect(jsonDecode(page.params), {'type': 'organization'});
    expect(page.card('Що зберегти з результату'), showsText(r'$org'));
    expect(page.card('Що зберегти з результату'), showsText('/items/0/id'));
    expect(page.hasCard('Що має бути в результаті'), isFalse);

    await page.keys.arrowDown();
    expect(page, showsText('Крок 2. Нарахувати зарплату за місяць'));
    expect(jsonDecode(page.params), {
      'org': r'$org',
      'period': r'$month',
      'post': true,
    });
    expect(page.card('Що має бути в результаті'), showsText('/status'));
    expect(page.card('Що має бути в результаті'), showsText('"POSTED"'));
    // The note is in its column of the list and under the step.
    expect(
      page,
      showsTextContaining('не закриє місяць без проведеного', times: 2),
    );
  });

  testWidgets('keys: Ctrl+C copies the params of the step, Enter opens its '
      'method, Esc returns to the step', (tester) async {
    final copied = captureClipboard(tester);
    final app = await pumpApiDocs(tester, location: _guide);
    var page = app.harness(ApiGuidePageHarness.kind);
    await page.keys.arrowDown();
    await page.keys.arrowDown();
    await page.keys.arrowDown();
    await page.copyParams();
    expect(jsonDecode(copied.single), {'org': r'$org', 'period': r'$month'});
    expect(app.screen.snack.message, 'Параметри кроку скопійовано');
    await page.keys.enter();
    expect(app.location, '/api-docs/method/closing.month.close');
    await app.screen.keys.escape();
    expect(app.location, _guide);
    page = app.harness(ApiGuidePageHarness.kind);
    expect(page.steps.selectedPosition, 3);
    expect(page, showsText('Крок 4. Закрити місяць'));
  });

  testWidgets('about the recipe: what it does, the norms, the notes, how '
      'to read the templates, the demo base', (tester) async {
    final app = await pumpApiDocs(tester, location: _guide);
    final page = app.harness(ApiGuidePageHarness.kind);
    await page.tabs.select('Про рецепт');
    expect(page, showsTextContaining('Нарахувати зарплату, переглянути'));
    expect(page.card('Норми'), showsTextContaining('П(С)БО 16 «Витрати»'));
    expect(page.card('Примітки'), showsTextContaining('x-confirmText'));
    expect(
      page.card('Як читати шаблони параметрів'),
      showsTextContaining(r'"$today" — робоча дата'),
    );
    expect(
      page.card('Демо-база').subtitle,
      'Рецепт виконується на демо-базі «demo_trade»',
    );
    expect(page.card('Демо-база'), showsText('demo_trade'));
  });

  testWidgets('an unknown recipe: the answer of the server; Esc goes to '
      'the recipes', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/guides/nope');
    final page = app.harness(ApiGuidePageHarness.kind);
    expect(page, showsTextContaining('Рецепт «nope» не знайдено'));
    await page.frame.back();
    expect(app.location, '/api-docs/guides');
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(tester, location: _guide);
      await resizeWindow(tester, size);
      final page = app.harness(ApiGuidePageHarness.kind);
      final sheet = app.shell.pageRect;
      expect(page.steps.rect.right, sheet.right);
      // The step under the cursor reaches the bottom of the window.
      expect(page.first(SplitPaneHarness.kind).rect.bottom, sheet.bottom);
      expect(tester.takeException(), isNull);
    });
  }
}
