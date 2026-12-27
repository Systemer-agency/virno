// Checks the workplace of a section on a phone and a tablet: the order of the
// blocks, the floating «Створити» button and its sheet, the «Потребує уваги»
// rows, the folded index, pulling the page down, the full-width search, and a
// tablet in portrait and landscape.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import 'section_page_harness.dart';

const _journal = {'kind': 'DOCUMENT_JOURNAL', 'section': 'sales'};

Map<String, JsonMap> _signals() => {
  'engine.unposted_documents': signalView(
    'engine.unposted_documents',
    3,
    text:
        'Реалізації товарів і послуг — 2, Повернення товарів від покупців — 1',
    target: {..._journal, 'status': 'DRAFT'},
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

final _docs = [
  for (var i = 0; i < 8; i++)
    {
      'id': '0192f000-0000-7000-8000-0000000000d$i',
      'type': 'trade.sales_invoice',
      'typeLabel': 'Реалізація товарів і послуг',
      'number': 'РН-00004$i',
      'date': '2026-03-1$i',
      'status': 'POSTED',
      'total': '48600.00',
      r'counterparty$': 'ТОВ «Бета-Опт»',
    },
];

FakeRpc _rpc({List<JsonMap>? docs}) {
  final rpc = standardRpc()..on('doc.list', (p) => page(docs ?? _docs));
  fakeWorkspace(rpc);
  fakeSignals(rpc, _signals());
  return rpc;
}

Future<(TestApp, SectionPageHarness)> _open(
  WidgetTester tester,
  Size window, {
  FakeRpc? rpc,
}) async {
  final app = await pumpApp(
    tester,
    rpc ?? _rpc(),
    location: '/section/sales',
    window: window,
  );
  return (app, app.harness(SectionPageHarness.kind));
}

void main() {
  // The widths of the columns follow their values, measured in the fonts of the
  // program.
  setUpAll(loadAppFonts);
  group('a phone', () {
    testWidgets('from the top: the search, «Створити» as a grid of two '
        'columns, «Потребує уваги» as rows, «Нещодавні», the folded index; '
        'the line of the area is under «ⓘ»', (tester) async {
      final (_, page) = await _open(tester, WindowSize.phone);
      expect(page.blockTitles, [
        'Створити',
        'Потребує уваги',
        'Нещодавні',
        'Усе в розділі',
      ]);
      // On a phone the «Створити» buttons are visible without a touch, right
      // under the search; the first one is the main one, and they are as tall
      // as a finger needs.
      final actions = page.actions;
      expect(actions.labels, hasLength(5));
      final first = actions.card('trade.sales_invoice');
      expect(first.isVisible, isTrue);
      expect(first.isPrimary, isTrue);
      expect(first.height, greaterThanOrEqualTo(DsSize.touchTarget));
      // A long name takes two lines, then «…», and is never cut across a line.
      expect(actions.namesCutAcross, isEmpty);
      expect(first.rect.top, greaterThan(page.search.rect.bottom));
      expect(first.rect.bottom, lessThan(page.attention.rect.top));
      // A grid of two columns (no sideways scroll), at most four buttons, then
      // «Ще 1»; no floating button over the content.
      expect(actions.isGrid, isTrue);
      expect(actions.scrollsSideways, isFalse);
      expect(actions.shownLabels, hasLength(DsWorkspace.actionGridShown));
      final second = actions.card('trade.customer_invoice').rect;
      expect(second.top, closeTo(first.rect.top, 1));
      expect(second.left, greaterThan(first.rect.right));
      expect(
        actions.card('trade.customer_return').rect.top,
        greaterThan(first.rect.bottom),
      );
      expect(actions.moreLabel, 'Ще 1');
      expect(page.has(FloatingActionHarness.kind), isFalse);
      expect(page.summary, isNull);
      expect(page.aboutButton.exists, isTrue);
      final search = page.search.rect;
      expect(
        page.search.field.size.height,
        greaterThanOrEqualTo(DsSize.touchTarget),
      );
      expect(page.attention.rect.top, greaterThan(search.bottom));

      // The rows: one column over the whole width, a finger's height.
      final tiles = page.attention.tiles;
      expect(tiles, hasLength(3));
      expect(page.attention.firstRowCount, 1);
      for (final t in tiles) {
        expect(t.size.width, closeTo(search.width, 1));
        expect(t.height, greaterThanOrEqualTo(DsWorkspace.touchRow));
      }

      // The index: the groups folded, their entries out of reach.
      expect(page.index.isAccordion, isTrue);
      expect(page.index.openGroups, isEmpty);
      expect(
        page.index.item('document', 'trade.sales_invoice').isVisible,
        isFalse,
      );
    });

    testWidgets('«Ще» opens the sheet: the actions of the area, then '
        '«Усі види документів…»; a row opens its form', (tester) async {
      final (app, page) = await _open(tester, WindowSize.phone);
      await page.actions.more.touch();
      final sheet = page.createSheet;
      expect(sheet.dialog.isPage, isTrue);
      expect(sheet.labels, [
        'Реалізація товарів і послуг',
        'Рахунок покупцю',
        'Повернення товарів від покупця',
        'Надходження оплати від покупця',
        'Коригування реалізації',
        'Усі види документів…',
      ]);
      await sheet.row('trade.sales_invoice').touch();
      expect(app.location, '/documents/new/trade.sales_invoice');
    });

    testWidgets('a section that makes no documents shows its fifth action in '
        'the place of «Ще 1»', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/section/catalogs',
        window: WindowSize.phone,
      );
      final actions = app.harness(SectionPageHarness.kind).actions;
      expect(actions.isGrid, isTrue);
      expect(actions.shownLabels, actions.labels);
      expect(actions.labels, hasLength(5));
      expect(actions.moreLabel, isNull);
    });

    testWidgets('«Адміністрування» folds its topics; under them are the '
        'buttons and the folded groups of «Довідники»', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/section/admin',
        window: WindowSize.phone,
      );
      final page = app.harness(SectionPageHarness.kind);
      expect(page.index.isAccordion, isTrue);
      expect(page.index.openGroups, isEmpty);
      expect(page.index.rect.bottom, lessThan(page.actions.rect.top));
      expect(page.actions.rect.bottom, lessThan(page.annexIndex.rect.top));
      final lists = page.annexIndex;
      expect(lists.openGroups, isEmpty);
      await lists.groupToggle('cash').ensureVisible();
      await lists.groupToggle('cash').touch();
      expect(lists.openGroups, ['cash']);
      await lists.item('catalog', 'currency').ensureVisible();
      await lists.item('catalog', 'currency').touch();
      expect(app.location, '/catalogs/currency');
    });

    testWidgets('«Усі види документів…» gives every type of the section', (
      tester,
    ) async {
      final (app, page) = await _open(tester, WindowSize.phone);
      await page.actions.more.touch();
      await page.createSheet.allTypes.touch();
      final dialog = app.screen.first(AppDialogHarness.kind);
      expect(dialog.title, 'Вид документа');
    });

    testWidgets('the search takes the keyboard: the results lie over the '
        'whole width', (tester) async {
      final (_, page) = await _open(tester, WindowSize.phone);
      await page.search.field.touch();
      await page.search.field.typeText('реал');
      await tester.pump(DsDuration.searchDebounce);
      await page.settle();
      // The card of the results is as wide as the field, its content inside its
      // padding.
      final results = page.results.rect;
      expect(
        results.width,
        closeTo(page.search.rect.width - 2 * DsSpace.lg, 1),
      );
      expect(results.left, closeTo(page.search.rect.left + DsSpace.lg, 1));
      await page.search.field.press(LogicalKeyboardKey.escape);
      await page.search.field.press(LogicalKeyboardKey.escape);
    });

    testWidgets('a group of the index unfolds under a finger and folds back; '
        'its entries are a finger\'s height', (tester) async {
      final (_, page) = await _open(tester, WindowSize.phone);
      final toggle = page.index.groupToggle('documents');
      await toggle.ensureVisible();
      expect(toggle.size.height, greaterThanOrEqualTo(DsSize.touchTarget));
      await toggle.touch();
      expect(page.index.openGroups, ['documents']);
      final entry = page.index.item('document', 'trade.sales_invoice');
      await entry.ensureVisible();
      expect(entry.isVisible, isTrue);
      expect(entry.size.height, greaterThanOrEqualTo(DsSize.touchTarget));
      expect(
        page.index.create('trade.sales_invoice').size,
        const Size.square(DsSize.touchTarget),
      );
      await toggle.touch();
      expect(page.index.openGroups, isEmpty);
      expect(entry.isVisible, isFalse);
    });

    testWidgets('the keyboard of a tablet walks the folded index: ↓ over the '
        'rows of the groups, → unfolds, ← folds', (tester) async {
      final (_, page) = await _open(tester, WindowSize.phone);
      await page.index.groupToggle('documents').focus();
      await page.index
          .groupToggle('documents')
          .press(LogicalKeyboardKey.arrowDown);
      expect(page.index.groupToggle('catalogs').hasFocus, isTrue);
      await page.index
          .groupToggle('catalogs')
          .press(LogicalKeyboardKey.arrowUp);
      await page.index
          .groupToggle('documents')
          .press(LogicalKeyboardKey.arrowRight);
      expect(page.index.openGroups, ['documents']);
      await page.index
          .groupToggle('documents')
          .press(LogicalKeyboardKey.arrowDown);
      expect(
        page.index.focusedItem,
        'section-item-document-trade.customer_invoice',
      );
      await page.index
          .groupToggle('documents')
          .press(LogicalKeyboardKey.arrowLeft);
      expect(page.index.openGroups, isEmpty);
      expect(page.index.groupToggle('documents').hasFocus, isTrue);
    });

    testWidgets('pulling the page down asks the numbers again, the heavy '
        'ones too', (tester) async {
      final rpc = _rpc();
      final (_, page) = await _open(tester, WindowSize.phone, rpc: rpc);
      final before = rpc.count('review.signal.list');
      await page.swipe(const Offset(0, 300));
      await tester.pump(const Duration(seconds: 1));
      await page.settle();
      // All of them, not the light ones alone: the light ones, then the heavy
      // ones by their codes.
      final asked = rpc.paramsOf('review.signal.list').skip(before).toList();
      expect(asked, hasLength(2));
      expect(asked.first['cost'], 'LIGHT');
      expect(asked.last['signals'], ['trade.customer_debts', 'trade.fx_terms']);
    });

    testWidgets('a finger held on a row: «Відкрити», «Що рахує цей показник»; '
        'the mouse held there opens no menu', (tester) async {
      final (app, page) = await _open(tester, WindowSize.phone);
      // The mouse held there is a slow click: it opens the target, no menu.
      await page.attention.tile('trade.unpaid_invoices').clickAndHold();
      expect(app.screen.has(ActionMenuHarness.kind), isFalse);
      expect(app.location, startsWith('/reports/trade.settlements'));
      app.router.pop();
      await page.settle();
      await page.attention.tile('trade.unpaid_invoices').touchAndHold();
      final menu = app.screen.first(ActionMenuHarness.kind);
      expect(menu.extraIds, ['ws-signal-open', 'ws-signal-explain']);
      // Uses the dictionary word «показник», not «сигнал».
      expect(
        menu.extraTextsOf('ws-signal-explain').first,
        'Що рахує цей показник',
      );
      await menu.touchExtra('ws-signal-open');
      expect(app.location, startsWith('/reports/trade.settlements'));
      // The «ⓘ» of a row is a finger-sized square now that a finger is in use.
      app.router.pop();
      await page.settle();
      expect(
        page.attention.tile('trade.unpaid_invoices').explainButton.size,
        const Size.square(DsSize.touchTarget),
      );
    });

    testWidgets('a phone held landscape: the same page, no floating button', (
      tester,
    ) async {
      final (_, page) = await _open(tester, WindowSize.phoneLandscape);
      expect(page.blockTitles, [
        'Створити',
        'Потребує уваги',
        'Нещодавні',
        'Усе в розділі',
      ]);
      expect(page.has(FloatingActionHarness.kind), isFalse);
    });

    testWidgets('«Нещодавні» are cards: the number and the type with the '
        'amount, the date and the counterparty under them', (tester) async {
      final (_, page) = await _open(tester, WindowSize.phone);
      final recent = page.recent;
      expect(recent.showsCards, isTrue);
      // Exactly five of the eight, at their own height.
      expect(recent.rowCount, DsWorkspace.recentPhoneCards);
      expect(
        recent.size.height,
        closeTo(DsWorkspace.recentPhoneCards * RowCard.collapsedHeight, 1),
      );
      final card = recent.card(0);
      expect(card.title, 'РН-000040 · Реалізація товарів і послуг');
      expect(card.amount, '48\u00a0600,00');
      expect(card.detail, '10.03.2026 · ТОВ «Бета-Опт»');
    });
  });

  group('a tablet', () {
    for (final (name, docs) in [('empty', <JsonMap>[]), ('full', _docs)]) {
      testWidgets('held upright, «Нещодавні» $name: as high as their rows, '
          'the legend right under them', (tester) async {
        final (_, page) = await _open(
          tester,
          WindowSize.tablet,
          rpc: _rpc(docs: docs),
        );
        final table = page.recent.rect;
        // An empty table takes the line of an empty table, a full one a row
        // each, under a header of one line or two (a label wraps and is never
        // cut).
        expect(
          table.height,
          lessThanOrEqualTo(
            page.recent.headerHeight +
                DsGrid.rowHeight * (docs.isEmpty ? 2 : docs.length) +
                // Columns wider than the tablet: the thumb under the rows.
                (page.recent.showsHorizontalThumb ? DsGrid.thumbPlace : 0) +
                2,
          ),
        );
        expect(
          page.legend.rect.top - page.recentBlock.rect.bottom,
          lessThanOrEqualTo(DsSpace.md + 1),
        );
        expect(page.index.exists, isFalse);
      });
    }

    testWidgets('held upright: «Створити» at the top, two signals in a row, '
        '«Нещодавні» under them, the index a grid of groups behind its button; '
        'no floating button', (tester) async {
      final (_, page) = await _open(tester, WindowSize.tablet);
      expect(page.blockTitles, ['Створити', 'Потребує уваги', 'Нещодавні']);
      expect(page.has(FloatingActionHarness.kind), isFalse);
      // A grid of at most two rows, or the grid of a phone when a row holds
      // fewer than two cells.
      expect(page.actions.isCells || page.actions.isGrid, isTrue);
      expect(page.actions.rowCount, lessThanOrEqualTo(DsWorkspace.actionRows));
      expect(page.attention.firstRowCount, 2);
      expect(page.recent.showsCards, isFalse);
      await page.openIndex();
      expect(page.index.isAccordion, isFalse);
      // The width decides the number of columns, and the groups flow down them
      // as in newspaper columns: the next column starts at the same top.
      expect(page.index.columns, 2);
      final documents = page.index.group('documents').rect;
      final next = page.index.groupLabels.length > 1
          ? page.index.group('catalogs').rect
          : null;
      expect(next, isNotNull);
      expect(
        next!.left > documents.right || next.top > documents.bottom,
        isTrue,
      );
    });

    testWidgets('a finger: no keys on the cards, no legend', (tester) async {
      final (app, page) = await _open(tester, WindowSize.tablet);
      expect(page.actions.card('trade.sales_invoice').shownKey, '1');
      await page.attention.tile('trade.unpaid_invoices').touchAndHold();
      await app.screen.keys.press(LogicalKeyboardKey.escape);
      expect(page.actions.card('trade.sales_invoice').shownKey, isNull);
      expect(page.legend.exists, isFalse);
    });

    testWidgets('held on its side: the desktop layout, the index behind its '
        'button', (tester) async {
      final (_, page) = await _open(tester, WindowSize.tabletLandscape);
      expect(page.has(FloatingActionHarness.kind), isFalse);
      expect(page.index.exists, isFalse);
      expect(page.bar.toggle.rect.bottom, lessThan(page.actions.rect.top));
      // A grid of at most two rows, or the grid of a phone when a row holds
      // fewer than two cells.
      expect(page.actions.isCells || page.actions.isGrid, isTrue);
      expect(page.actions.rowCount, lessThanOrEqualTo(DsWorkspace.actionRows));
    });
  });
}
