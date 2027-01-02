import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/help/help_book.dart' show bookQueryMax;

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_book.dart';
import '../../../../support/fake_help.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_auth.dart';
import '../../../../support/test_app.dart';
import '../help_page_harness.dart';
import '../help_page_test.dart' show about, sales, vat;

/// A page of «Можливості програми» with a code of the program and a number
/// of a clause.
const codes = '''---
id: codes
title: Коди й пункти
order: 200
status: ready
---

## Реалізація

Документ `trade.sales_invoice`; база ПДВ — пп. 14.1.36 ПКУ.
''';

FakeHelpSource _pages() => FakeHelpSource({
  'about': about,
  'sales': sales,
  'vat': vat,
  'codes': codes,
});

FakeBook _book() => sampleBook(rules: 3)
  ..found.addAll({
    'TRD-77': [
      bookHit(
        'book/trade/trade-1',
        'Торгівля і розрахунки з контрагентами — Торгівля, частина 1 з 1',
        score: 2,
        excerpt: 'Правило **TRD-77**: залік авансу.',
        heading: '`trade/rule-3`',
        anchor: 'traderule-3',
      ),
    ],
    'аванс': [
      bookHit(
        'book/trade/trade-1',
        'Торгівля, частина 1 з 1',
        score: 10,
        excerpt: '**Аванс** покупця 1 200,00',
      ),
      bookHit(
        'book/trade',
        'Торгівля і розрахунки з контрагентами',
        score: 6,
        excerpt: 'Закупівля, **аванси** й залік',
      ),
    ],
  });

void main() {
  testWidgets('a code finds its rule in the book: the hit says '
      'it is from «Облікові правила», its fragment opens the rule', (
    tester,
  ) async {
    final rpc = standardRpc();
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('TRD-77');
    expect(rpc.lastParams('help.search'), {
      'query': 'TRD-77',
      'part': 'BOOK',
      'limit': 20,
    });
    final results = help.results;
    expect(results.hitIds, ['book/trade/trade-1']);
    final hit = results.hit('book/trade/trade-1');
    expect(hit.subtitle, 'Облікові правила');
    expect(hit, showsText('trade/rule-3'));
    await hit.first(WidgetHarness.kind).tap();
    expect(app.location, startsWith('/help/book/trade/trade-1'));
    // The card opens the page, and a fragment opens the rule under its heading.
    await help.search('TRD-77');
    await help.results.hit('book/trade/trade-1').heading.tap();
    expect(app.location, '/help/book/trade/trade-1');
  });

  testWidgets('two parts with their titles and counts, each hit with its '
      'part; the hits of the open page first; five of a part, then «Показати '
      'всі»', (tester) async {
    final rpc = standardRpc();
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('аванс');
    // «Можливості програми» comes first, and the book is under its own title: a
    // hit of the book that scores higher does not go above them.
    expect(help.results.hitIds, ['sales', 'book/trade/trade-1', 'book/trade']);
    expect(help.results.partTitle('features'), 'Можливості програми — 1');
    expect(help.results.partTitle('book'), 'Облікові правила — 2');
    expect(
      help.results.summary,
      'Можливості програми: 1 · Облікові правила: 2',
    );
    expect(help.results.hit('sales').subtitle, 'Можливості програми');
    expect(help.results.hit('book/trade').subtitle, 'Облікові правила');
  });

  testWidgets('the hits of the open page come first in their part; a part '
      'shows five hits and «Показати всі»', (tester) async {
    final rpc = standardRpc();
    final book = _book();
    book.found['правило'] = [
      for (var n = 1; n <= 7; n++)
        bookHit(
          'book/p$n',
          'Сторінка $n',
          score: 10 - n,
          excerpt: '**правило**',
        ),
    ];
    book.install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/book/vat',
      // Room for all eight of them.
      window: const Size(1600, 1200),
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    // An open page among the hits: it is first.
    rpc.on('help.search', (p) {
      final hits = [
        ...book.found['правило']!,
        bookHit('book/vat', 'ПДВ', score: 1, excerpt: '**правило**'),
      ];
      return {
        'words': ['правило'],
        'synonyms': const <Object>[],
        'total': hits.length,
        'hits': hits,
      };
    });
    await help.search('правило');
    expect(help.results.hitIds, [
      'book/vat',
      'book/p1',
      'book/p2',
      'book/p3',
      'book/p4',
    ]);
    await help.results.showAll('book');
    expect(help.results.hitIds, hasLength(8));
  });

  testWidgets('a code with `_` and a number of a clause find the page of '
      '«Можливості програми» that has them, and only it', (tester) async {
    final rpc = standardRpc();
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('sales_invoice');
    expect(help.results.hitIds, ['codes']);
    await help.search('14.1.36');
    expect(help.results.hitIds, ['codes']);
    await help.search('14.1.37');
    expect(help.results.hitIds, isEmpty);
    expect(help.results, showsTextContaining('нічого не знайдено'));
  });

  testWidgets('before the login only «Можливості програми» are searched: no '
      'part of the book, no line about it', (tester) async {
    final rpc = withAuth(standardRpc());
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('ПН');
    expect(help.results.hitIds, ['vat', 'sales']);
    expect(help.results.bookLine('note'), isNotShown);
    expect(help.results.part('book'), isNotShown);
    expect(help.results.summary, 'Можливості програми: 2');
    expect(rpc.count('help.search'), 0);
  });

  testWidgets('more pages of the book than shown: the line says so; a failed '
      'search of the book keeps the other hits and repeats on «Повторити»', (
    tester,
  ) async {
    final rpc = standardRpc();
    final book = _book()..install(rpc);
    rpc.on('help.search', (p) {
      final hits = book.found[p['query']] ?? const [];
      return {
        'words': ['аванс'],
        'synonyms': const <Object>[],
        'total': 57,
        'hits': hits,
      };
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('аванс');
    expect(
      help.results.bookLine('more'),
      showsTextContaining('Показано 2 найкращих сторінок із 57'),
    );

    var failing = true;
    rpc.on('help.search', (p) {
      if (failing) {
        throw const RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер обліку недоступний',
        );
      }
      return {
        'words': ['накладн'],
        'synonyms': const <Object>[],
        'total': 0,
        'hits': const <Object>[],
      };
    });
    await help.search('накладн');
    expect(help.results.hitIds, ['sales', 'vat']);
    expect(
      help.results.bookLine('error'),
      showsTextContaining('Пошук в облікових правилах не вдався'),
    );
    failing = false;
    await help.results.retryBook();
    expect(help.results.bookLine('error').exists, isFalse);
    expect(help.results.hitIds, ['sales', 'vat']);
  });

  testWidgets('keys: Ctrl+Shift+F into the search, ↓ onto the first hit, ↓ on, '
      'Enter opens it; Esc closes the search', (tester) async {
    final rpc = standardRpc();
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.pageHasFocus, isTrue);
    await help.searchByKey();
    expect(help.searchHasFocus, isTrue);
    await help.search('аванс');
    await help.keys.arrowDown();
    expect(help.results.hit('sales').hasFocus, isTrue);
    // Moves to the fragment of the first hit, then to the first hit of the
    // book.
    await help.keys.arrowDown();
    await help.keys.arrowDown();
    expect(help.results.hit('book/trade/trade-1').hasFocus, isTrue);
    await help.keys.enter();
    expect(app.location, '/help/book/trade/trade-1');
    // Esc goes back to the same results, with the keyboard on the same hit; ↓
    // to the next hit and Enter, without typing again.
    await help.escape();
    expect(app.location, '/help/about');
    expect(help.results.exists, isTrue);
    expect(help.results.hit('book/trade/trade-1').hasFocus, isTrue);
    await help.keys.arrowDown();
    await help.keys.arrowDown();
    expect(help.results.hit('book/trade').hasFocus, isTrue);
    await help.keys.enter();
    expect(app.location, '/help/book/trade');
    await help.back();
    // Esc in the results closes the search; the page is as it was.
    await help.escape();
    expect(help.results.exists, isFalse);
    expect(help, showsText('Тестова версія для бухгалтерів.'));
  });

  testWidgets('on a phone the search stays on top: the hits of both parts '
      'take the whole width, a hit of the book opens its page', (tester) async {
    final rpc = standardRpc();
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
      window: WindowSize.phone,
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('аванс');
    expect(help.results.rect.width, WindowSize.phone.width);
    expect(help.results.hitIds, ['sales', 'book/trade/trade-1', 'book/trade']);
    expect(help.results.hit('book/trade').subtitle, 'Облікові правила');
    await help.results.hit('book/trade').ensureVisible();
    await help.results.hit('book/trade').heading.touch();
    expect(app.location, '/help/book/trade');
    expect(help.book.rect.width, WindowSize.phone.width);
  });

  testWidgets('a pasted page (over 200 characters) is not sent to the search '
      'of the book: the line says to shorten it', (tester) async {
    final rpc = standardRpc();
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('аванс ' * 40);
    expect(rpc.count('help.search'), 0);
    expect(help.results.bookLine('note'), showsTextContaining('до 200 знаків'));
  });

  testWidgets('the edge of the query is that of `help.search` (200): 200 '
      'characters are sent, 201 are not', (tester) async {
    final rpc = standardRpc();
    _book().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/about',
      help: _pages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    final at200 = 'аванс ${'а' * (bookQueryMax - 6)}';
    expect(at200.length, bookQueryMax);
    await help.search(at200);
    expect(rpc.lastParams('help.search')['query'], at200);
    rpc.clearCalls();
    final at201 = '$at200б';
    await help.search(at201);
    expect(rpc.count('help.search'), 0);
    expect(
      help.results.bookLine('note'),
      showsTextContaining('до $bookQueryMax знаків'),
    );
  });
}
