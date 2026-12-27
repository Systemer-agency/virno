// Checks the workplace of a section: the blocks from the server's metadata, the
// keys, the states, the refresh after a change, and the index that keeps every
// item of the menu.
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_sections.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import 'section_page_harness.dart';

const _journal = {'kind': 'DOCUMENT_JOURNAL', 'section': 'sales'};

/// The numbers of «Продаж»: drafts, invoices without payment, the tax
/// invoices to register (overdue), no debts; the export terms are zero.
Map<String, JsonMap> _salesSignals() => {
  'engine.unposted_documents': signalView(
    'engine.unposted_documents',
    3,
    text:
        'Реалізації товарів і послуг — 2, Повернення товарів від покупців — 1',
    target: {
      ..._journal,
      'status': 'DRAFT',
      'from': '2026-03-01',
      'to': '2026-03-31',
      'postable': true,
      'includeDeleted': false,
    },
  ),
  'trade.unpaid_invoices': signalView(
    'trade.unpaid_invoices',
    7,
    text: 'на 184 560,00 грн, найстаріший — 12 днів',
    target: {'kind': 'REPORT', 'code': 'trade.settlements', 'run': true},
  ),
  'vat.registration_deadlines': signalView(
    'vat.registration_deadlines',
    2,
    text: 'прострочено 1, найближчий строк — 15.12.2026',
    severity: 'ERROR',
    target: {'kind': 'PROCESSOR', 'code': 'vat.deadlines'},
  ),
  'trade.customer_debts': signalView('trade.customer_debts', 0, cost: 'HEAVY'),
  'trade.fx_terms': signalView('trade.fx_terms', 0, cost: 'HEAVY'),
};

FakeRpc _rpc({
  Map<String, JsonMap>? signals,
  Map<String, String> failed = const {},
  List<JsonMap> docs = const [],
}) {
  final rpc = standardRpc()..on('doc.list', (p) => page(docs));
  fakeWorkspace(rpc);
  fakeSignals(rpc, signals ?? _salesSignals(), failed: failed);
  return rpc;
}

final _doc = {
  'id': '0192f000-0000-7000-8000-0000000000d1',
  'type': 'trade.sales_invoice',
  'typeLabel': 'Реалізація товарів і послуг',
  'number': 'РН-000042',
  'date': '2026-03-18',
  'status': 'POSTED',
  'total': '24000.00',
  r'counterparty$': 'ТОВ «Альфа»',
};

Future<(TestApp, SectionPageHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  String section = 'sales',
  Size window = const Size(1440, 900),
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: '/section/$section',
    window: window,
  );
  return (app, app.harness(SectionPageHarness.kind));
}

/// The number of index columns of [section] in a window [width] wide.
Future<int> _indexColumns(
  WidgetTester tester,
  String section,
  double width,
) async {
  final (_, page) = await _open(
    tester,
    _rpc(),
    section: section,
    window: Size(width, 900),
  );
  return (await page.openIndex()).columns;
}

void main() {
  group('blocks', () {
    testWidgets('one title bar — the icon of the section, its name, the line '
        'of the area, the search —; «Створити», «Потребує уваги», '
        '«Нещодавні»; «Усе в розділі» is a button under the title', (
      tester,
    ) async {
      final (_, page) = await _open(tester, _rpc(docs: [_doc]));
      expect(page.frame.title, 'Продаж');
      expect(page.sectionMark, isShown);
      // The search is in the title bar, level with the title.
      expect(
        page.search.rect.top,
        lessThan(page.frame.rect.top + DsPage.titleBarHeight),
      );
      expect(
        page.summary,
        'Реалізація товарів і послуг, рахунки покупцям, повернення від '
        'покупців, розрахунки з покупцями',
      );
      expect(page.search.hint, 'Знайти в розділі «Продаж»');
      expect(page.blockTitles, ['Створити', 'Потребує уваги', 'Нещодавні']);
      expect(page.index.exists, isFalse);
      expect(page.bar.toggle, isShown);
      expect(page.bar.toggle.rect.bottom, lessThan(page.actions.rect.top));
      // The names of the actions come from the metadata.
      expect(page.actions.labels, [
        'Реалізація товарів і послуг',
        'Рахунок покупцю',
        'Повернення товарів від покупця',
        'Надходження оплати від покупця',
        'Коригування реалізації',
      ]);
      expect(page.actions.card('trade.sales_invoice').shownKey, '1');
      expect(page.actions.card('trade.sales_invoice').isPrimary, isTrue);
      // A grid of cells of one width, at most two rows; what does not fit is
      // behind «Ще N».
      expect(page.actions.isCells, isTrue);
      expect(page.actions.rowCount, lessThanOrEqualTo(DsWorkspace.actionRows));
      expect(page.actions.cellWidths, hasLength(1));
      // Compact cells, not cards: in two lines of a name, or in three when all
      // of them then stand in one row.
      for (final c in page.actions.cards) {
        expect(
          c.height,
          lessThanOrEqualTo(page.actions.rowCount == 1 ? 66 : 48),
        );
      }
      // The zeros are not shown.
      expect(page.attention.labels, [
        'Непроведені документи',
        'Рахунки без оплати',
        'ПН не зареєстровано',
      ]);
      final unpaid = page.attention.tile('trade.unpaid_invoices');
      expect(unpaid.number, '7');
      expect(unpaid.sentence, 'на 184 560,00 грн, найстаріший — 12 днів');
      expect(
        page.attention.tile('vat.registration_deadlines').tone,
        StatusTone.error,
      );
      expect(
        page.attention.tile('engine.unposted_documents').tone,
        StatusTone.neutral,
      );
      expect(page.recentBlock.caption.text, 'Останні в розділі');
      expect(page.recent.cell(0, 'Внутрішній №').text, 'РН-000042');
      expect(page.legend.text, contains('1–5 — створити'));
      // The zeros: one quiet line under the tiles, not tiles.
      expect(page.attention.zeroLine.text, contains('Борги покупців'));
      // The tiles of a row are as wide and as high as each other, never lower
      // than the token (a longer text makes the whole row taller).
      final sizes = {for (final t in page.attention.tiles) t.size};
      expect(sizes, hasLength(1));
      expect(
        sizes.single.height,
        greaterThanOrEqualTo(DsWorkspace.signalLineHeight),
      );
      expect(page.textsCutAcross, isEmpty);
    });

    testWidgets('the index is the menu: every item of `meta.sections` of the '
        'section, by the same key, in its group and order', (tester) async {
      final (_, page) = await _open(tester, _rpc());
      final sales = visibleOnly(recordedSections('trade'))
          .firstWhere((s) => s['code'] == 'sales');
      final groups = [
        for (final g in asJsonList(sales['groups'], 'groups')) asJsonMap(g),
      ];
      await page.openIndex();
      expect(page.index.groupLabels, [for (final g in groups) g['label']]);
      expect(page.index.itemKeys, [
        for (final g in groups)
          for (final i in asJsonList(g['items'], 'items').map(asJsonMap))
            'section-item-${(i['kind']! as String).toLowerCase()}-${i['code']}',
      ]);
      expect(page.index.create('trade.sales_invoice'), isShown);
    });

    testWidgets(
      '1280×700: the buttons, what needs attention in three columns and '
      'the beginning of «Нещодавні» on the first screen over the whole width; '
      '«Нещодавні» keep five rows',
      (tester) async {
        final (_, page) = await _open(
          tester,
          _rpc(docs: [for (var i = 0; i < 12; i++) _doc]),
          window: const Size(1280, 700),
        );
        expect(page.attention.firstRowCount, 3);
        expect(page.recentTitle.rect.bottom, lessThan(700));
        expect(
          page.recentBlock.rect.height,
          greaterThanOrEqualTo(DsWorkspace.recentMinRows * DsSize.gridRow),
        );
      },
    );

    testWidgets('the columns of «Усе в розділі» follow the width alone, never '
        'the number of the entries', (tester) async {
      // A long index («Склад» has 30 entries or more) and a short one get the
      // same columns at the same width: as many as fit.
      const widths = [900.0, 1280.0, 1440.0, 1920.0, 2560.0];
      final long = {
        for (final w in widths) w: await _indexColumns(tester, 'inventory', w),
      };
      final short = {
        for (final w in widths) w: await _indexColumns(tester, 'sales', w),
      };
      expect(long, short);
      expect(long.values, everyElement(greaterThan(1)));
    });

    testWidgets('2560×1440: what needs attention in more columns, the contents '
        'whole without scrolling', (tester) async {
      final rpc = _rpc(
        signals: {
          ..._salesSignals(),
          'trade.customer_debts': signalView(
            'trade.customer_debts',
            4,
            text: 'на 96 200,00 грн',
            severity: 'WARNING',
            cost: 'HEAVY',
          ),
        },
      );
      final (_, page) = await _open(
        tester,
        rpc,
        window: const Size(2560, 1440),
      );
      expect(page.attention.firstRowCount, 4);
      await page.openIndex();
      expect(page.index.rect.bottom, lessThanOrEqualTo(1440));
    });

    testWidgets('a narrow window: the index stays behind its button', (
      tester,
    ) async {
      final (_, page) = await _open(
        tester,
        _rpc(),
        window: const Size(900, 900),
      );
      // A grid of at most two rows (or the grid of a phone when a row holds
      // fewer than two cells); the rest is behind «Ще N».
      expect(page.actions.isCells || page.actions.isGrid, isTrue);
      expect(page.actions.rowCount, lessThanOrEqualTo(DsWorkspace.actionRows));
      expect(
        page.actions.shownLabels.length +
            int.parse(page.actions.moreLabel!.replaceFirst('Ще ', '')),
        5,
      );
      expect(page.index.exists, isFalse);
      expect(page.bar.toggle.rect.bottom, lessThan(page.actions.rect.top));
    });
  });

  group('the keys', () {
    testWidgets('1…5 run the cards; a digit without a card and a letter '
        'start the search with themselves', (tester) async {
      // As on the web, the page types a key whose text did not arrive.
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      // Every button fits whole in the line (the test font is wide).
      final (app, page) = await _open(
        tester,
        _rpc(),
        window: const Size(2560, 1440),
      );
      await app.screen.keys.pressCharacter(LogicalKeyboardKey.digit1, '1');
      expect(app.location, '/documents/new/trade.sales_invoice');
      app.router.pop();
      await app.screen.settle();

      await page.actions.card('trade.customer_return').focus();
      await app.screen.keys.pressCharacter(LogicalKeyboardKey.digit4, '4');
      expect(app.location, '/documents/new/cash.bank_receipt');
      app.router.pop();
      await app.screen.settle();

      await page.actions.card('trade.customer_return').focus();
      await app.screen.keys.typeKeys('7');
      expect(page.search.field.hasFocus, isTrue);
      expect(page.search.query, '7');
      // A digit typed in the field stays in the field.
      await app.screen.keys.typeKeys('1');
      expect(page.search.query, '71');
      expect(app.location, '/section/sales');
    });

    testWidgets('a letter from a card starts the search; Esc clears it, Esc '
        'again gives the page the keyboard back', (tester) async {
      final (app, page) = await _open(tester, _rpc());
      await page.actions.card('trade.sales_invoice').focus();
      await app.screen.keys.typeKeys('р');
      expect(page.search.query, 'р');
      expect(page.results, isShown);
      await app.screen.keys.escape();
      expect(page.search.query, '');
      expect(page.search.field.hasFocus, isTrue);
      await app.screen.keys.escape();
      expect(page.search.field.hasFocus, isFalse);
      expect(app.location, '/section/sales');
    });

    testWidgets('Ctrl+F — to the search; Tab goes block to block; the arrows '
        'move between the cards and on to the tiles', (tester) async {
      // Every button fits whole in the line (the test font is wide).
      final (app, page) = await _open(
        tester,
        _rpc(),
        window: const Size(2560, 1440),
      );
      await app.screen.keys.ctrl(LogicalKeyboardKey.keyF);
      expect(page.search.field.hasFocus, isTrue);
      await app.screen.keys.tab();
      expect(page.bar.toggle.hasFocus, isTrue);
      await app.screen.keys.tab();
      expect(page.actions.focusedLabel, 'Реалізація товарів і послуг');
      await app.screen.keys.arrowRight();
      await app.screen.keys.arrowRight();
      expect(page.actions.focusedLabel, 'Повернення товарів від покупця');
      // One stop of Tab a block: from the third card on to the tiles.
      await app.screen.keys.tab();
      expect(page.actions.focusedLabel, isNull);
      expect(page.attention.focusedLabel, 'Непроведені документи');
      await app.screen.keys.shiftTab();
      // Back to the card Tab stopped at last.
      expect(page.actions.focusedLabel, 'Повернення товарів від покупця');
      await app.screen.keys.arrowDown();
      expect(page.attention.focusedLabel, isNotNull);
      await app.screen.keys.arrowRight();
      expect(page.attention.focusedLabel, 'Рахунки без оплати');
      await app.screen.keys.enter();
      expect(app.location, startsWith('/reports/trade.settlements'));
    });

    testWidgets('Tab and Shift+Tab go through the blocks in the order of the '
        'page, whatever order they were built in: the search, «Усе в розділі», '
        '«Створити», «Потребує уваги», «Нещодавні»', (tester) async {
      final (app, page) = await _open(tester, _rpc(docs: [_doc]));
      // The blocks come with the answers of the server after the row (the
      // order their nodes join the tree), as on a live server.
      await app.screen.keys.ctrl(LogicalKeyboardKey.keyF);
      List<String?> walk(List<String?> stops) => [
        for (final (i, s) in stops.indexed)
          if (i == 0 || stops[i - 1] != s) s,
      ];
      final forward = <String?>[page.focusedBlock];
      for (var i = 0; i < 9; i++) {
        await app.screen.keys.tab();
        forward.add(page.focusedBlock);
        if (page.focusedBlock == null) break;
      }
      expect(walk(forward), [
        'search',
        'bar',
        'actions',
        'attention',
        'recent',
        null,
      ]);
      await app.screen.keys.shiftTab();
      final back = <String?>[page.focusedBlock];
      for (var i = 0; i < 9; i++) {
        await app.screen.keys.shiftTab();
        back.add(page.focusedBlock);
        if (page.focusedBlock == 'search') break;
      }
      expect(walk(back), ['recent', 'attention', 'actions', 'bar', 'search']);
    });

    testWidgets('Ins: «Створити…» — the document types of the section, those '
        'of the cards first', (tester) async {
      final (app, _) = await _open(tester, _rpc());
      await app.screen.keys.insertRow();
      // The fake server knows one type of the section.
      final types = app.screen.first(CreateTypeDialogHarness.kind);
      expect(types.labels, ['Реалізація товарів і послуг']);
      await types.choose('trade.sales_invoice');
      expect(app.location, '/documents/new/trade.sales_invoice');
    });

    testWidgets('Ins on a journal of the index creates a document of it', (
      tester,
    ) async {
      final (app, page) = await _open(tester, _rpc());
      await page.openIndex();
      await page.index.item('document', 'trade.debt_offset').focus();
      await app.screen.keys.insertRow();
      expect(app.location, '/documents/new/trade.debt_offset');
    });

    testWidgets('Shift+F1 on a tile tells what it counts; Ctrl+Shift+F5 '
        'counts every signal again', (tester) async {
      final rpc = _rpc();
      final (app, page) = await _open(tester, rpc);
      await page.attention.tile('vat.registration_deadlines').focus();
      await app.screen.keys.shift(LogicalKeyboardKey.f1);
      final dialog = app.screen.dialog;
      expect(dialog.title, 'ПН не зареєстровано');
      expect(dialog, showsTextContaining('п. 201.10 ПКУ'));
      await dialog.close();
      final before = rpc.count('review.signal.list');
      await page.attention.tile('trade.unpaid_invoices').focus();
      await app.screen.keys.refresh();
      // The light ones, then the heavy ones by their codes.
      final asked = rpc.paramsOf('review.signal.list').skip(before).toList();
      expect(asked, hasLength(2));
      expect(asked.first['cost'], 'LIGHT');
      expect(asked.last['cost'], isNull);
      expect(asked.last['signals'], ['trade.customer_debts', 'trade.fx_terms']);
    });
  });

  group('the states', () {
    // Empty tiles for every signal would mostly disappear with their zeros, and
    // the page would jump on every entry into a section.
    testWidgets('before the numbers come: the place of a row, no empty '
        'tiles; what is counted is named when the wait is long', (
      tester,
    ) async {
      final answer = Completer<Object?>();
      final rpc = _rpc();
      final counted = rpc.handlerOf('review.signal.list')!;
      rpc.on('review.signal.list', (p) async {
        await answer.future;
        return counted(p);
      });
      final (app, page) = await _open(tester, rpc);
      expect(page.attention.tiles, isEmpty);
      expect(
        page.attention.firstCount.rect.height,
        DsWorkspace.signalLineHeight,
      );
      expect(
        page.attention.countingLine.text,
        'Рахується: «Непроведені документи», «Рахунки без оплати», «ПН не '
        'зареєстровано», «Борги покупців понад 30 днів», «Строки '
        'розрахунків за експортом»',
      );
      // The cards appear immediately because they come from the menu.
      expect(page.actions.labels, hasLength(5));
      answer.complete();
      await app.screen.settle();
      expect(page.attention.tile('engine.unposted_documents').number, '3');
    });

    testWidgets('every signal zero: one line «Усе гаразд» with what was '
        'checked', (tester) async {
      final (_, page) = await _open(
        tester,
        _rpc(
          signals: {for (final c in _salesSignals().keys) c: signalView(c, 0)},
        ),
      );
      expect(page.attention.tiles, isEmpty);
      expect(
        page.attention.allGood.text,
        'Усе гаразд. Перевірено: «Непроведені документи», «Рахунки без '
        'оплати», «ПН не зареєстровано», «Борги покупців понад 30 днів», '
        '«Строки розрахунків за експортом»',
      );
    });

    testWidgets('one signal failed: its tile says so and «Повторити» asks for '
        'it alone', (tester) async {
      final signals = _salesSignals()..remove('trade.unpaid_invoices');
      final rpc = _rpc(
        signals: signals,
        failed: {'trade.unpaid_invoices': 'Не вдалося порахувати: збій'},
      );
      final (_, page) = await _open(tester, rpc);
      final tile = page.attention.tile('trade.unpaid_invoices');
      expect(tile.state, SignalTileState.failed);
      expect(page.attention.tile('engine.unposted_documents').number, '3');
      fakeSignals(rpc, _salesSignals());
      await tile.retryButton.tap();
      expect(rpc.lastParams('review.signal.list')['signals'], [
        'trade.unpaid_invoices',
      ]);
      expect(page.attention.tile('trade.unpaid_invoices').number, '7');
      expect(page.attention.tile('engine.unposted_documents').number, '3');
    });

    testWidgets('the whole call failed: an error in the block, the other '
        'blocks work', (tester) async {
      final rpc = _rpc(docs: [_doc]);
      rpc.onError(
        'review.signal.list',
        const RpcException(code: RpcErrorCode.internalError, message: 'збій'),
      );
      final (_, page) = await _open(tester, rpc);
      expect(page.attention.error, isShown);
      expect(page.actions.labels, hasLength(5));
      expect(page.recent.cell(0, 'Внутрішній №').text, 'РН-000042');
      fakeSignals(rpc, _salesSignals());
      await page.attention.error.retry();
      expect(page.attention.tile('engine.unposted_documents').number, '3');
    });

    testWidgets('more tiles than two rows hold: «Ще N»', (tester) async {
      // Two tiles in a row in a window this narrow: two rows hold four.
      final (_, page) = await _open(
        tester,
        _rpc(
          signals: {
            for (final c in _salesSignals().keys)
              c: signalView(c, 1, target: _journal),
          },
        ),
        window: const Size(660, 1000),
      );
      expect(page.attention.tiles, hasLength(4));
      expect(page.attention.more.label, 'Ще 1');
      await page.attention.more.tap();
      expect(page.attention.tiles, hasLength(5));
    });

    testWidgets('a document written elsewhere: the light signals are asked '
        'again once, after a pause', (tester) async {
      final rpc = _rpc();
      final (app, _) = await _open(tester, rpc);
      final before = rpc.count('review.signal.list');
      app.feed.push({'entity': 'DOCUMENT', 'id': 'd1', 'action': 'SAVED'});
      app.feed.push({'entity': 'DOCUMENT', 'id': 'd2', 'action': 'SAVED'});
      await tester.pump(const Duration(milliseconds: 1500));
      await app.screen.settle();
      expect(rpc.count('review.signal.list'), before + 1);
      expect(rpc.lastParams('review.signal.list')['cost'], 'LIGHT');
    });

    testWidgets('a rate entered elsewhere: the light signals are asked again '
        '(«Потребує перезакриття»); a sign-in of another user '
        'asks nothing', (tester) async {
      final rpc = _rpc();
      final (app, _) = await _open(tester, rpc);
      final before = rpc.count('review.signal.list');
      app.feed.push({'entity': 'SESSION', 'id': 's1', 'action': 'LOGIN'});
      await tester.pump(const Duration(milliseconds: 1500));
      await app.screen.settle();
      expect(rpc.count('review.signal.list'), before);
      app.feed.push({'entity': 'RATES', 'id': 'USD', 'action': 'CHANGED'});
      await tester.pump(const Duration(milliseconds: 1500));
      await app.screen.settle();
      expect(rpc.count('review.signal.list'), before + 1);
    });

    testWidgets('a document written in its form over the page: back in the '
        'section the light signals are asked again', (tester) async {
      // Ins → a sales invoice → Ctrl+S → Esc, and the tile must not keep
      // «Усе гаразд» while the server counts the new draft
      final rpc = _rpc()..on('doc.get', (p) => _doc);
      final (app, _) = await _open(tester, rpc);
      final before = rpc.count('review.signal.list');
      unawaited(app.router.push('/documents/${_doc['id']}'));
      await app.screen.settle();
      app.feed.push({'entity': 'DOCUMENT', 'id': 'd1', 'action': 'SAVED'});
      await tester.pump(const Duration(milliseconds: 1500));
      await app.screen.settle();
      // While a form covers it, the page makes no requests.
      expect(rpc.count('review.signal.list'), before);
      app.router.pop();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 1500));
      await app.screen.settle();
      expect(rpc.count('review.signal.list'), before + 1);
      expect(rpc.lastParams('review.signal.list')['cost'], 'LIGHT');
    });

    testWidgets('back from a page over it the light signals are asked again '
        'even when no change was heard meanwhile', (tester) async {
      // A page out of view does not get the poll (its listeners are paused), so
      // returning to it makes the request.
      final rpc = _rpc()..on('doc.get', (p) => _doc);
      final (app, _) = await _open(tester, rpc);
      final before = rpc.count('review.signal.list');
      unawaited(app.router.push('/documents/${_doc['id']}'));
      await app.screen.settle();
      app.router.pop();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 1500));
      await app.screen.settle();
      expect(rpc.count('review.signal.list'), before + 1);
      expect(rpc.lastParams('review.signal.list')['cost'], 'LIGHT');
    });

    testWidgets('a new base without an organization: «Спершу створіть '
        'організацію» and the wizard', (tester) async {
      final rpc = _rpc()..on('catalog.list', (p) => page(const []));
      final (_, section) = await _open(tester, rpc);
      expect(section.noOrganization, showsText('Спершу створіть організацію'));
    });

    testWidgets(
      'no right to create: no block «Створити», no Ins in the legend; '
      'Ins says why',
      (tester) async {
        final rpc = _rpc();
        final ws = workspaceOf();
        final sales = ws['sales']!;
        fakeWorkspace(
          rpc,
          workspaces: {
            'sales': {...sales, 'actions': const <Object?>[]},
          },
        );
        final base = rpc.handlerOf('meta.sections')!;
        rpc.on('meta.sections', (p) async {
          return [
            for (final s in asJsonList(await base(p), 's').map(asJsonMap))
              {
                ...s,
                'groups': [
                  for (final g in asJsonList(s['groups'], 'g').map(asJsonMap))
                    {
                      ...g,
                      'items': [
                        for (final i in asJsonList(
                          g['items'],
                          'i',
                        ).map(asJsonMap))
                          {...i, 'create': false},
                      ],
                    },
                ],
              },
          ];
        });
        final (app, page) = await _open(tester, rpc);
        expect(page.has(WorkspaceActionsHarness.kind), isFalse);
        expect(page.attention.labels, isNotEmpty);
        // The legend does not offer what Ins cannot do.
        expect(page.legend.text, isNot(contains('Ins')));
        await app.screen.keys.insertRow();
        expect(
          app.screen.snack.message,
          'Немає права створювати документи розділу «Продаж»',
        );
      },
    );
  });

  group('the actions of the core', () {
    testWidgets('«Звітність»: 1 — «Оборотно-сальдова відомість», 2 — «Усі '
        'звіти»; no signal, no block «Потребує уваги»', (tester) async {
      final (app, page) = await _open(tester, _rpc(), section: 'reporting');
      expect(page.actions.labels, ['Оборотно-сальдова відомість', 'Усі звіти']);
      expect(page.has(AttentionBlockHarness.kind), isFalse);
      // With no journal and no signal, the index takes the main column under
      // the cards, as wide as they are, instead of leaving an empty column
      // beside it.
      expect(page.has(RecentBlockHarness.kind), isFalse);
      expect(page.index.rect.top, greaterThan(page.actions.rect.bottom));
      expect(page.index.rect.width, greaterThan(page.actions.rect.width * 0.9));
      await page.actions.card('trial_balance').click();
      expect(app.location, startsWith('/reports/trial_balance'));
      app.router.pop();
      await app.screen.settle();
      await page.actions.card('reporting.allReports').click();
      expect(app.location, '/reports');
    });

    testWidgets('«Закриття»: «Закриття місяця і року» opens the closing', (
      tester,
    ) async {
      final (app, page) = await _open(tester, _rpc(), section: 'closing');
      expect(page.actions.labels, ['Закриття місяця і року']);
      await page.actions.card('closing.month').click();
      expect(app.location, startsWith('/closing'));
    });

    testWidgets('«Довідники» on «Адміністрування»: the lists used most under '
        'the name of the block, 1 opens the first; the button and the search '
        'say «Відкрити», not «Створити»', (tester) async {
      final (app, page) = await _open(tester, _rpc(), section: 'admin');
      expect(page.frame.title, 'Адміністрування');
      expect(page.blockTitles, isEmpty);
      expect(page.actions.title, showsText('Довідники'));
      expect(page.actions.labels, [
        'Контрагенти',
        'Номенклатура',
        'Договори',
        'Працівники',
        'Склади',
      ]);
      expect(
        page.actions.card('counterparty').semanticLabel,
        'Відкрити: Контрагенти, клавіша 1',
      );
      await page.actions.card('item').click();
      expect(app.location, '/catalogs/item');
      app.router.pop();
      await app.screen.settle();
      await app.screen.keys.pressCharacter(LogicalKeyboardKey.digit1, '1');
      expect(app.location, '/catalogs/counterparty');
    });

    testWidgets('«Адміністрування»: its topics, then the buttons and the lists '
        'of «Довідники»; ↓ and ↑ walk from one block to the next', (
      tester,
    ) async {
      final (app, page) = await _open(tester, _rpc(), section: 'admin');
      expect(page.index.groupLabels, [
        'База і доступ',
        'Налаштування',
        'Довідка й підтримка',
        'Інтеграції',
      ]);
      final lists = page.annexIndex;
      expect(lists.groupLabels.first, 'Основні');
      expect(lists.groupLabels, containsAll(['Кадри', 'Рахунки й норми']));
      expect(page.index.rect.bottom, lessThan(page.actions.rect.top));
      expect(page.actions.rect.bottom, lessThan(lists.rect.top));
      await page.actions.card('counterparty').focus();
      await app.screen.keys.arrowUp();
      expect(page.index.hasFocus, isTrue);
      await page.actions.card('counterparty').focus();
      await app.screen.keys.arrowDown();
      expect(page.annexIndex.hasFocus, isTrue);
      await lists.item('catalog', 'currency').tap();
      expect(app.location, '/catalogs/currency');
    });

    testWidgets('the address of «Довідники» opens «Адміністрування» at the '
        'block', (tester) async {
      final (_, page) = await _open(
        tester,
        _rpc(),
        section: 'catalogs',
        window: const Size(1280, 560),
      );
      expect(page.frame.title, 'Адміністрування');
      // The block is scrolled into the window, under the title bar.
      expect(page.actions.rect.top, lessThan(560 / 2));
      expect(page.index.rect.top, lessThan(page.frame.rect.top));
    });

    testWidgets('the search of «Адміністрування» finds a list by its name and '
        'says where it is', (tester) async {
      final (app, page) = await _open(tester, _rpc(), section: 'admin');
      await page.search.field.tap();
      await page.search.field.typeText('валюти');
      await tester.pump(DsDuration.searchDebounce * 2);
      await page.settle();
      expect(page.results.hits.first, startsWith('Валюти'));
      expect(page.results.hits.first, contains('Довідники · Банк і каса'));
      await app.screen.keys.enterAsTheBrowser();
      expect(app.location, '/catalogs/currency');
    });

    testWidgets('a section whose actions make documents keeps «Створити»', (
      tester,
    ) async {
      final (_, page) = await _open(tester, _rpc());
      expect(page.blockTitles, contains('Створити'));
      expect(
        page.actions.card('trade.sales_invoice').semanticLabel,
        startsWith('Створити: '),
      );
    });
  });

  group('a server without the workplace', () {
    testWidgets('no `workspace`: no cards and no tiles; the index and the '
        'latest documents work, nothing counted by the client', (tester) async {
      final rpc = standardRpc()..on('doc.list', (p) => page([_doc]));
      final (_, section) = await _open(tester, rpc);
      expect(section.has(WorkspaceActionsHarness.kind), isFalse);
      expect(section.has(AttentionBlockHarness.kind), isFalse);
      expect(section.recentTitle, isShown);
      expect(rpc.count('review.signal.list'), 0);
      expect(
        rpc.paramsOf('doc.list').where((p) => p['status'] == 'DRAFT'),
        isEmpty,
      );
    });

    testWidgets(
      'the section page lists its latest documents; Enter opens one',
      (tester) async {
        final rpc = standardRpc()..on('doc.list', (p) => page([_doc]));
        final (app, section) = await _open(tester, rpc);
        final p = rpc
            .paramsOf('doc.list')
            .firstWhere((p) => p['status'] == null);
        expect(p['types'], contains('trade.sales_invoice'));
        expect(p['limit'], 50);
        expect(p['ascending'], false);
        final recent = section.recent;
        expect(recent.cell(0, 'Внутрішній №').text, 'РН-000042');
        expect(recent.cell(0, 'Сума').text, '24\u{00A0}000,00');
        await recent.cell(0, 'Внутрішній №').tap();
        expect(recent.hasFocus, isTrue);
        await recent.keys.enter();
        expect(app.location, '/documents/0192f000-0000-7000-8000-0000000000d1');
      },
    );
  });

  group('the index', () {
    testWidgets(
      '«Звітність»: «Усі звіти» opens the list of every report; the star of a report row and Ctrl+D on it put it in the favourites of the base',
      (tester) async {
        final prefs = <String, Object?>{};
        final rpc = standardRpc()
          ..on('ui.prefs.get', (_) => {'values': prefs})
          ..on('ui.prefs.set', (p) {
            prefs.addAll(asJsonMap(p['values']));
            return {'values': prefs};
          });
        final (app, section) = await _open(tester, rpc, section: 'reporting');
        expect(
          section.item('processor', 'reporting.allReports'),
          showsText('Усі звіти'),
        );

        final star = section.star('trial_balance');
        expect(star.icon, DsIcons.star);
        await star.tap();
        expect(section.star('trial_balance').icon, DsIcons.starred);
        expect(prefs['favoriteReports'], ['trial_balance']);

        // Ctrl+D on the row of another report
        await section.item('report', 'account_card').focus();
        await app.screen.keys.ctrl(LogicalKeyboardKey.keyD);
        expect(section.star('account_card').icon, DsIcons.starred);
        expect(prefs['favoriteReports'], ['trial_balance', 'account_card']);
        // Ctrl+D again removes it from the favourites.
        await app.screen.keys.ctrl(LogicalKeyboardKey.keyD);
        expect(section.star('account_card').icon, DsIcons.star);
        expect(prefs['favoriteReports'], ['trial_balance']);

        await section.openItem('processor', 'reporting.allReports');
        expect(app.location, '/reports');
      },
    );

    testWidgets('a finger: the star of a report row takes the square of '
        'DsSize.touchTarget, the mouse keeps the small one', (tester) async {
      final prefs = <String, Object?>{};
      final rpc = standardRpc()
        ..on('ui.prefs.get', (_) => {'values': prefs})
        ..on('ui.prefs.set', (p) {
          prefs.addAll(asJsonMap(p['values']));
          return {'values': prefs};
        });
      final (_, section) = await _open(tester, rpc, section: 'reporting');
      expect(
        section.star('trial_balance').size,
        const Size.square(DsSize.iconButtonDense),
      );
      await section.star('trial_balance').touch();
      expect(prefs['favoriteReports'], ['trial_balance']);
      expect(
        section.star('trial_balance').size,
        const Size.square(DsSize.touchTarget),
      );
      await section.star('trial_balance').click();
      expect(prefs['favoriteReports'], isEmpty);
      expect(
        section.star('trial_balance').size,
        const Size.square(DsSize.iconButtonDense),
      );
    });
  });
}
