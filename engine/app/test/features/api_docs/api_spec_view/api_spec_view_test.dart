// Tests «Специфікація (JSON)» of «Опис API» on real responses: the call the
// page is built from, the response as the server gave it, copying, the lazy
// list of a big response, the semantics, the keys and the window sizes.
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/typed_ahead.dart';
import 'package:oblik/features/api_docs/api_docs_api.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';
import '../api_docs_fixtures.dart';
import 'api_spec_view_harness.dart';

const _tab = 'Специфікація (JSON)';

String _pretty(String fixture) =>
    const JsonEncoder.withIndent('  ').convert(apiFixture(fixture));

/// Opens [location] and its tab «Специфікація (JSON)».
Future<(TestApp, ApiSpecViewHarness)> _openSpec(
  WidgetTester tester,
  String location, {
  FakeRpc? rpc,
}) async {
  final app = await pumpApiDocs(tester, location: location, rpc: rpc);
  // Puts every tab of the strip on the screen (the font of the tests is wider
  // than the font of the program, and the contents beside the page are as wide
  // as the longest module name needs).
  await resizeWindow(tester, const Size(2560, 1440));
  await app.screen.first(SectionTabsHarness.kind).select(_tab);
  return (app, app.harness(ApiSpecViewHarness.kind));
}

void main() {
  test('a call is written as a person sends it and is the same call for '
      'the page and its tab', () {
    expect(
      ApiCall.method('trade.basis.fill').text,
      'api.method {"name": "trade.basis.fill"}',
    );
    expect(ApiCall.overview.text, 'api.overview {}');
    expect(
      ApiCall.module('vat').text,
      'api.module {"code": "vat", "detail": "FULL"}',
    );
    expect(
      ApiCall.schema('doc:trade.sales_invoice').text,
      'api.schema {"ref": "doc:trade.sales_invoice"}',
    );
    expect(ApiCall.guide('close_month'), ApiCall.guide('close_month'));
    expect(
      ApiCall.schema('doc:x', purpose: 'POST'),
      isNot(ApiCall.schema('doc:x')),
    );
  });

  testWidgets('a method: the call, what the text is, the answer the page '
      'is built from — without asking the server again', (tester) async {
    final rpc = apiDocsRpc();
    final (app, spec) = await _openSpec(
      tester,
      '/api-docs/method/doc.post',
      rpc: rpc,
    );
    expect(app.screen.hasId('tab:api-method-tab-spec'), isTrue);
    expect(
      spec.callLine,
      'Специфікація методу у форматі OpenRPC — відповідь виклику '
      'api.method {"name": "doc.post"}',
    );
    expect(
      spec.note,
      'Це опис методу, який отримує ШІ-агент або скрипт, а не формат '
      'відповіді самого методу — його дивіться у вкладці «Результат».',
    );
    // The answer as a tree: its members in the order the server gave them,
    // their nodes open.
    final tree = spec.tree;
    expect(tree.paths.first, 'apiHash');
    expect(tree.rowText('apiHash'), startsWith('apiHash: "sha256:'));
    expect(
      [
        for (final p in tree.paths)
          if (!p.contains('.') && !p.contains('[')) p,
      ],
      ['apiHash', 'method', 'components', 'errorHints', 'related'],
    );
    expect(tree.rowText('method.name'), 'name: "doc.post"');
    expect(rpc.count('api.method'), 1);
  });

  testWidgets('copying: «Копіювати» and Ctrl+C on the text — the whole '
      'answer; Ctrl+Shift+C — the call', (tester) async {
    final copied = captureClipboard(tester);
    final (app, spec) = await _openSpec(tester, '/api-docs/method/doc.post');
    await spec.copyButton.tap();
    expect(copied.single, _pretty('api.method.doc.post'));
    expect(app.screen.snack.message, 'Специфікацію скопійовано');

    await spec.focusText();
    await spec.copy();
    expect(copied.last, _pretty('api.method.doc.post'));
    await spec.copyCall();
    expect(copied.last, 'api.method {"name": "doc.post"}');
  });

  testWidgets('a big answer is a lazy tree: only the rows on the screen '
      'are built; End goes to the end', (tester) async {
    final (_, spec) = await _openSpec(tester, '/api-docs/module/vat');
    expect(
      spec.callLine,
      'Специфікація модуля — відповідь виклику '
      'api.module {"code": "vat", "detail": "FULL"}',
    );
    final tree = spec.tree;
    await tree.expandButton.tap();
    expect(tree.rowCount, greaterThan(1000));
    expect(tree.builtPositions.length, lessThan(tree.rowCount ~/ 10));
    expect(tree.builtPositions.first, 0);

    await spec.focusText();
    await spec.keys.end();
    expect(tree.cursor, tree.rowCount - 1);
    expect(tree.builtPositions, contains(tree.rowCount - 1));
    await spec.keys.home();
    expect(tree.builtPositions.first, 0);
  });

  testWidgets('the search over the answer (Ctrl+F from the buttons) finds a '
      'value in a closed node and opens the way to it', (tester) async {
    final (app, spec) = await _openSpec(tester, '/api-docs/module/vat');
    final tree = spec.tree;
    // Clicking the tab leaves the keyboard on the tab strip.
    await app.screen.first(SectionTabsHarness.kind).tabBar.focus();
    await spec.keys.ctrl(LogicalKeyboardKey.keyF);
    expect(tree.searchHasFocus, isTrue);
    await spec.copyButton.focus();
    expect(tree.searchHasFocus, isFalse);
    await spec.keys.ctrl(LogicalKeyboardKey.keyF);
    expect(tree.searchHasFocus, isTrue);
    await tree.searchFor('vat.erpnStatus.list');
    expect(tree.hitCount, startsWith('1 з '));
    expect(tree.currentPath, isNotNull);
    expect(tree.markedIn(tree.currentPath!), ['vat.erpnStatus.list']);
    // Ctrl+C copies the whole answer, not the open part
    final copied = captureClipboard(tester);
    await tree.focus();
    await spec.copy();
    expect(copied.single, _pretty('api.module.vat.full'));
  });

  testWidgets(
    'Ctrl+F from the strip of the tabs and the letters at once: every letter is in the search (web, «єсв» became «» or «св»)',
    (tester) async {
      // The browser's text input is not the search's yet.
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      final (app, spec) = await _openSpec(tester, '/api-docs/module/vat');
      // The key reaches a handler of the hardware keyboard before the door of
      // the keys, and the key itself does not end the typing it began.
      await app.screen.first(SectionTabsHarness.kind).tabBar.focus();
      await spec.keys.ctrlThenType(LogicalKeyboardKey.keyF, 'erpn');
      expect(spec.tree.searchHasFocus, isTrue);
      expect(spec.tree.search.text, 'erpn');
    },
  );

  testWidgets('Ctrl+F typed in a panel of a module beside the tab stays the '
      'panel\'s: the search over the tree does not take the keyboard', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      apiDocsRpc(),
      location: '/api-docs/module/vat',
      modules: withTestPanel(),
    );
    await resizeWindow(tester, const Size(2560, 1440));
    await app.screen.first(SectionTabsHarness.kind).select(_tab);
    final spec = app.harness(ApiSpecViewHarness.kind);
    await app.shell.keys.ctrlShift(LogicalKeyboardKey.keyL);
    final input = app.screen.byKey(
      TextFieldHarness.kind,
      const Key('test-panel-input'),
    );
    await input.tap();
    expect(app.shell.docks.panelHasFocus, isTrue);
    await app.shell.keys.ctrl(LogicalKeyboardKey.keyF);
    expect(spec.tree.searchHasFocus, isFalse);
    expect(app.shell.docks.panelHasFocus, isTrue);
  });

  testWidgets('a schema: the call names the purpose shown; another purpose '
      'is another call', (tester) async {
    final rpc = apiDocsRpc();
    final (app, spec) = await _openSpec(
      tester,
      '/api-docs/schema/doc%3Atrade.sales_invoice',
      rpc: rpc,
    );
    expect(app.screen.hasId('tab:api-schema-tab-spec'), isTrue);
    expect(
      spec.callLine,
      'Схема типу у форматі JSON Schema — відповідь виклику '
      'api.schema {"ref": "doc:trade.sales_invoice", "purpose": "SAVE"}',
    );
    expect(spec.note, contains('у вкладці «Поля»'));
    expect(spec.tree.rowText('ref'), 'ref: "doc:trade.sales_invoice"');
  });

  testWidgets('the data of an error: the tab of the fields is named as it '
      'is on the page', (tester) async {
    final (_, spec) = await _openSpec(
      tester,
      '/api-docs/schema/error%3AVALIDATION',
    );
    expect(spec.callLine, endsWith('api.schema {"ref": "error:VALIDATION"}'));
    expect(spec.note, contains('у вкладці «Дані помилки»'));
  });

  testWidgets('a recipe and the overview have the tab too', (tester) async {
    var (app, spec) = await _openSpec(tester, '/api-docs/guides/close_month');
    expect(app.screen.hasId('tab:api-guide-tab-spec'), isTrue);
    expect(
      spec.callLine,
      'Рецепт — відповідь виклику api.guide {"topic": "close_month"}',
    );
    expect(spec.tree.paths.take(2), ['apiHash', 'guide']);

    app.router.go('/api-docs');
    await app.screen.settle();
    await app.screen.first(SectionTabsHarness.kind).select(_tab);
    spec = app.harness(ApiSpecViewHarness.kind);
    expect(app.screen.hasId('tab:api-overview-tab-spec'), isTrue);
    expect(spec.callLine, 'Огляд API — відповідь виклику api.overview {}');
  });

  testWidgets('keys: Ctrl+PgDn reaches the tab, the first control takes the '
      'keyboard, Tab goes to the search and the tree, Ctrl+C there copies '
      'the whole answer', (tester) async {
    final copied = captureClipboard(tester);
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/guides/close_month',
    );
    final tabs = app.screen.first(SectionTabsHarness.kind);
    await tabs.tabBar.next();
    await tabs.tabBar.next();
    expect(tabs.selectedLabel, _tab);
    final spec = app.harness(ApiSpecViewHarness.kind);
    expect(spec.copyButton.hasFocus, isTrue);
    await spec.keys.press(LogicalKeyboardKey.tab);
    expect(spec.copyCallButton.hasFocus, isTrue);
    await spec.keys.press(LogicalKeyboardKey.tab);
    expect(spec.tree.searchHasFocus, isTrue);
    await spec.keys.press(LogicalKeyboardKey.tab);
    expect(spec.textHasFocus, isTrue);
    await spec.copy();
    expect(copied.single, _pretty('api.guide.close_month'));
    expect(app.screen.snack.message, 'Специфікацію скопійовано');
  });

  for (final size in [const Size(1280, 700), const Size(1920, 1080)]) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final (app, spec) = await _openSpec(tester, '/api-docs/module/vat');
      await resizeWindow(tester, size);
      final text = spec.textRect;
      final sheet = app.shell.pageRect;
      expect(text.right, sheet.right);
      expect(text.bottom, sheet.bottom);
      expect(tester.takeException(), isNull);
      expect(app.screen, isNotNull);
    });
  }
}
