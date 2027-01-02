// The frame of «Опис API»: the contents, the search, the keys between the
// panes, «Назад», the identifiers and the window sizes.
import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart'
    show refKeepsTypedKeys;

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import 'api_docs_frame_harness.dart';

/// As wide as [WindowSize.phone] and higher, so that more cards are in sight.
final _tallPhone = Size(WindowSize.phone.width, 1200);

void main() {
  testWidgets('the contents list the overview, the model, the recipes, '
      'every module and namespace; Enter opens the entry', (tester) async {
    final app = await pumpApiDocs(tester);
    final frame = app.harness(ApiDocsFrameHarness.kind);
    final overview = apiFixture('api.overview');
    final modules = (overview['modules']! as List).length;
    final namespaces = (overview['namespaces']! as List).length;
    expect(frame.nav.rowCount, 3 + modules + namespaces);
    expect(frame.nav.columnTexts('Зміст').take(3), [
      'Огляд',
      'Модель даних',
      'Рецепти',
    ]);
    expect(frame.nav.columnTexts('Код'), containsAll(['vat', 'doc.*']));
    // The entry of the open page is under the cursor.
    expect(frame.nav.selectedIndex, 0);
    expect(frame, showsTextContaining('virno 0.10.0 · ', times: null));

    await frame.nav.rowWithText('vat').select();
    await frame.nav.openSelected();
    expect(app.location, '/api-docs/module/vat');
    final module = app.harness(ApiDocsFrameHarness.kind);
    expect(
      module.nav.row(module.nav.selectedPosition).cellTexts,
      contains('vat'),
    );
  });

  testWidgets('a module in the contents is named by its name, not by the '
      'line of what it does; the line is under the name', (tester) async {
    final app = await pumpApiDocs(tester);
    final frame = app.harness(ApiDocsFrameHarness.kind);
    final modules = [
      for (final m in apiFixture('api.overview')['modules']! as List)
        m as Map<String, Object?>,
    ];
    // Every module, including those scrolled out of view, shows its name next
    // to the code.
    final names = frame.nav.columnTexts('Зміст');
    final codes = frame.nav.columnTexts('Код');
    final lines = frame.nav.columnTexts('Що в ньому');
    for (final m in modules) {
      final at = codes.indexOf(m['code']! as String);
      expect(names[at], m['label'], reason: '${m['code']}');
      expect(names[at], isNot(m['summary']), reason: '${m['code']}');
      expect(lines[at], m['summary'], reason: '${m['code']}');
    }
    // Next to the page too, an entry is a card: the name, and under it the code
    // and what the module does, with no tooltip to hover for.
    expect(frame.nav.showsCards, isTrue);
    final vat = frame.nav.rowWithText('vat');
    expect(vat.cellTexts, [
      'ПДВ',
      'vat',
      'Податкові накладні, ЄРПН, декларація',
    ]);
    expect(vat, showsText('ПДВ'));
    expect(vat, showsTextContaining('Податкові накладні, ЄРПН, декларація'));
    expect(vat.cell('Зміст').tooltip, isNull);
    // An entry that is not a module has its name only.
    expect(frame.nav.rowWithText('Огляд').cellTexts, ['Огляд', '', '']);
  });

  for (final size in windowSizes) {
    testWidgets('${size.width.toInt()}×${size.height.toInt()}: the name of '
        'every module is whole in the contents, and what the module does is '
        'read at the row the keyboard is on', (tester) async {
      final app = await pumpApiDocs(tester);
      await resizeWindow(tester, size);
      final frame = app.harness(ApiDocsFrameHarness.kind);
      final modules = {
        for (final m in apiFixture('api.overview')['modules']! as List)
          (m as Map<String, Object?>)['code']! as String: m,
      };
      // The page takes the keyboard for a while when it opens.
      await frame.waitPastKeepFocus();
      await frame.nav.focus();
      var seen = 0;
      for (var i = 0; i < frame.nav.rowCount; i++) {
        final row = frame.nav.row(frame.nav.selectedPosition);
        final m = modules[row.cell('Код').text];
        if (m != null) {
          seen++;
          final name = m['label']! as String;
          expect(textIsCut(row, name), isFalse, reason: name);
          expect(row, showsTextContaining(m['summary']! as String));
        }
        await app.screen.keys.arrowDown();
      }
      expect(seen, modules.length);
      expect(tester.takeException(), isNull);
    });
  }

  // In the browser, `page:/api-docs…` would go missing after a page loaded its
  // data: the scroll of the tabs would merge into the node of the page, its
  // role would change, and the web engine would make a new element without the
  // identifier.
  testWidgets('the node of the page keeps its role when the data comes: '
      'the content does not merge into it', (tester) async {
    final rpc = apiDocsRpc();
    final full = rpc.handlerOf('api.module')!;
    rpc.onError(
      'api.module',
      const RpcException(code: -32603, message: 'Внутрішня помилка'),
    );
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/module/vat',
    );
    final frame = app.harness(ApiDocsFrameHarness.kind);
    const id = 'page:/api-docs/module/:code';
    final before = frame.pageNodeShape(id);
    rpc.on('api.module', full);
    await frame.first(ErrorPanelHarness.kind).retry();
    expect(frame.grid('apiDocs.methods').rowCount, 18);
    expect(frame.pageNodeShape(id), before);
  });

  testWidgets('the page opens with the keyboard on its main part; F6 goes '
      'to the contents and back', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final frame = app.harness(ApiDocsFrameHarness.kind);
    final methods = frame.grid('apiDocs.methods');
    expect(methods.hasFocus, isTrue);
    expect(frame.searchHasFocus, isFalse);

    await methods.keys.arrowDown();
    expect(methods.selectedPosition, 1);
    await frame.switchPane();
    expect(frame.navHasFocus, isTrue);
    await frame.keys.arrowDown();
    await frame.switchPane();
    // The keyboard is back where it was, on the same row.
    expect(methods.hasFocus, isTrue);
    expect(methods.selectedPosition, 1);
  });

  // On the web with the semantics tree on, the browser moved the keyboard
  // right after the overview appeared: into the search or onto «Назад».
  testWidgets('until the user acts, a keyboard moved away by someone else '
      'returns to the page; after a key it stays where the user puts it', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final frame = app.harness(ApiDocsFrameHarness.kind);
    final methods = frame.grid('apiDocs.methods');
    expect(methods.hasFocus, isTrue);
    // Not a key, not a click: the focus is moved by the program.
    await frame.searchField.focus();
    expect(methods.hasFocus, isTrue);
    expect(frame.searchHasFocus, isFalse);

    await methods.keys.arrowDown();
    await frame.searchField.focus();
    expect(frame.searchHasFocus, isTrue);
  });

  // The period is counted in frames on the clock of the test, not on the wall
  // clock: a loaded machine does not end it early, and after it the keyboard
  // stays where the program put it.
  testWidgets('the page takes the keyboard back only for a while after it '
      'appeared', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final frame = app.harness(ApiDocsFrameHarness.kind);
    final methods = frame.grid('apiDocs.methods');
    expect(methods.hasFocus, isTrue);
    await frame.waitPastKeepFocus();
    await frame.searchField.focus();
    expect(frame.searchHasFocus, isTrue);
    expect(methods.hasFocus, isFalse);
  });

  testWidgets('typing outside a field searches: the results replace the '
      'page, ↓ goes to them, Enter opens, Esc returns step by step', (
    tester,
  ) async {
    // As in a browser, the first letter gives the keyboard to the search, and
    // the next ones reach it as keys before the browser delivers their text.
    refKeepsTypedKeys = true;
    addTearDown(() => refKeepsTypedKeys = kIsWeb);
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    var frame = app.harness(ApiDocsFrameHarness.kind);
    await frame.typeAhead('накладна');
    // Every letter is in the search, none is lost.
    expect(frame.searchField.text, 'накладна');
    expect(frame.searchHasFocus, isTrue);
    expect(frame.isSearching, isTrue);
    expect(frame.title, 'Пошук: накладна');
    expect(frame.results.columnTexts('Що відкрити'), [
      'doc:production.material_issue',
      'doc:vat.tax_invoice',
      'regform:F1201016',
      'regform:J1201016',
      'register_tax_invoices',
      'doc:vat.incoming_tax_invoice',
      'report:vat.control',
      'report:vat.register_in',
      'report:vat.register_out',
      'regform:F1201216',
      'regform:J1201216',
      'production.materials.fill',
      'vat.taxInvoice.generate',
      'taxes_due',
    ]);
    expect(frame.results.columnTexts('Вид').first, 'Тип документа');
    expect(frame, showsText('Знайдено: 14 · шукали за словами: накладна'));

    await frame.keys.arrowDown();
    expect(frame.results.hasFocus, isTrue);
    await frame.keys.arrowDown();
    await frame.keys.enter();
    expect(app.location, '/api-docs/schema/doc%3Avat.tax_invoice');

    // Esc: back to the results, with the cursor where it was.
    await app.harness(ApiDocsFrameHarness.kind).back();
    expect(app.location, '/api-docs/module/vat');
    frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.isSearching, isTrue);
    expect(frame.results.selectedPosition, 1);
    // Esc: the search is closed, the page is back with the keyboard.
    await frame.back();
    expect(frame.isSearching, isFalse);
    expect(frame.searchField.text, isEmpty);
    expect(frame.title, 'ПДВ');
    expect(frame.grid('apiDocs.methods').hasFocus, isTrue);
    // Esc on a page opened by its address goes to the overview.
    await frame.back();
    expect(app.location, '/api-docs');
  });

  // No typed letter may be lost, including the first letter of a word typed in
  // the contents (otherwise «Зар» becomes «ар»).
  for (final word in ['Зар', 'vat', '1001']) {
    testWidgets('typing «$word» in the contents searches for all of it', (
      tester,
    ) async {
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
      final frame = app.harness(ApiDocsFrameHarness.kind);
      await frame.waitPastKeepFocus();
      await frame.nav.focus();
      expect(frame.navHasFocus, isTrue);
      await frame.typeAhead(word);
      expect(frame.searchField.text, word);
      expect(frame.searchHasFocus, isTrue);
    });
  }

  testWidgets('a search that finds nothing says what to try', (tester) async {
    final app = await pumpApiDocs(tester);
    final frame = app.harness(ApiDocsFrameHarness.kind);
    await frame.search('щось інше');
    expect(frame.isSearching, isTrue);
    expect(frame.results.isEmpty, isTrue);
    expect(
      frame,
      showsTextContaining(
        'За запитом «щось інше» в описі API нічого не '
        'знайдено',
      ),
    );
    // The data of the database is not searched here, and the hint says where to
    // search it.
    expect(frame.searchHint.message, contains('catalog.list'));
    await frame.searchField.clear();
    expect(frame.isSearching, isFalse);
    expect(frame.title, 'Опис API');
  });

  testWidgets('«Назад»: Alt+← from the overview leads to «Адміністрування»', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester);
    final frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.backButton.tooltip, 'До розділу «Адміністрування» (Esc)');
    await frame.backByArrow();
    expect(app.location, '/section/admin');
  });

  testWidgets('identifiers: the page, the contents, «Назад»', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final ids = app.screen.semanticsIds;
    expect(
      ids,
      containsAll([
        'page:/api-docs/module/:code',
        'grid:apiDocs.nav',
        'grid:apiDocs.nav/0',
        'action:api-docs-back',
        'grid:apiDocs.methods',
        'section:admin',
      ]),
    );
    // Each identifier is in one place only.
    expect(ids.toSet().length, ids.length);
  });

  for (final size in windowSizes) {
    testWidgets('fills the window ${size.width.toInt()}×'
        '${size.height.toInt()}: the contents and the page reach its '
        'edges', (tester) async {
      final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
      await resizeWindow(tester, size);
      final frame = app.harness(ApiDocsFrameHarness.kind);
      final sheet = app.shell.pageRect;
      // The frame takes the whole sheet of the page.
      expect(frame.rect.right, sheet.right);
      expect(frame.rect.bottom, sheet.bottom);
      // The contents: a share of the width within its limits.
      final nav = frame.nav.rect;
      expect(nav.width, inInclusiveRange(240, 420));
      // The table of the page fills the rest, down to the bottom.
      final methods = frame.grid('apiDocs.methods').rect;
      // The list lies on its sheet at the margins of the page.
      expect(methods.right, sheet.right - DsPage.gutter);
      expect(methods.bottom, sheet.bottom - DsPage.gutter);
      expect(methods.left, greaterThan(nav.right));
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('on a phone the page takes the width; «Зміст» shows the '
      'contents instead, an entry opens its page', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    await resizeWindow(tester, _tallPhone);
    var frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.nav, isNotShown);
    final methods = frame.grid('apiDocs.methods').rect;
    expect(methods.right, WindowSize.phone.width);
    expect(methods.width, greaterThan(250));
    await frame.contentsButton.touch();
    expect(frame.nav, isShown);
    expect(frame.grid('apiDocs.methods'), isNotShown);
    // The contents use the width: the card of a module shows its name and,
    // under it, what it does, not in a tooltip that a finger never sees.
    expect(frame.nav.showsCards, isTrue);
    expect(frame.nav.rowWithText('vat').cellTexts, [
      'ПДВ',
      'vat',
      'Податкові накладні, ЄРПН, декларація',
    ]);
    expect(frame.nav, showsText('ПДВ'));
    expect(
      frame.nav,
      showsTextContaining('Податкові накладні, ЄРПН, декларація'),
    );
    // In the touch mode one tap on a row opens it (mob-t2).
    await frame.nav.rowWithText('Модель даних').touch();
    expect(app.location, '/api-docs/model');
    frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.nav, isNotShown);
  });

  testWidgets('on a phone a module of the contents is a card: its name on '
      'the first line, its code and what it does under it, within the '
      'width', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    await resizeWindow(tester, _tallPhone);
    final frame = app.harness(ApiDocsFrameHarness.kind);
    await frame.contentsButton.touch();
    expect(frame.nav.showsCards, isTrue);
    final modules = [
      for (final m in apiFixture('api.overview')['modules']! as List)
        m as Map<String, Object?>,
    ];
    final shown = frame.nav.rowsShown;
    var cards = 0;
    for (var p = 0; p < shown; p++) {
      final row = frame.nav.row(p);
      final code = row.cellTexts[1];
      final m = modules.where((m) => m['code'] == code).firstOrNull;
      if (m == null) continue;
      cards++;
      // The title of the card is the name, not the line, and the line is under
      // it; nothing of the card goes outside the window.
      expect(row.cellTexts, [m['label'], code, m['summary']], reason: code);
      expect(row, showsText(m['label']! as String), reason: code);
      expect(textIsCut(row, m['label']! as String), isFalse, reason: code);
      expect(row, showsTextContaining(code), reason: code);
      expect(row.rect.left, greaterThanOrEqualTo(0), reason: code);
      expect(row.rect.right, lessThanOrEqualTo(WindowSize.phone.width));
      // A finger sees no tooltip: the line is on the card itself.
      expect(row.cell('Зміст').tooltip, isNull, reason: code);
    }
    expect(cards, greaterThan(5));
    expect(frame.nav, showsTextContaining('Податкові накладні, ЄРПН'));
    expect(tester.takeException(), isNull);
  });
}
