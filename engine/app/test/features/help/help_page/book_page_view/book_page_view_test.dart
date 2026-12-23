import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/help/help_book.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_book.dart';
import '../../../../support/fake_help.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_auth.dart';
import '../../../../support/test_app.dart';
import '../help_page_harness.dart';

const _part = '/help/book/trade/trade-1';

void main() {
  testWidgets('a page of rules: the title of the part under its area, the '
      'heading of a rule without the marks of code, the table of entries '
      'scrolls sideways by itself', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
    );
    final book = app.harness(HelpPageHarness.kind).book;
    expect(book.frame.title, 'Торгівля, частина 1 з 1');
    expect(
      book.frame.subtitle,
      'Облікові правила · Торгівля і розрахунки з контрагентами',
    );
    expect(book, showsText('trade/rule-1'));
    expect(book, showsText('311', times: null));
    expect(book, showsText('1 200,1'));
    expect(book.sidewaysTables, greaterThanOrEqualTo(1));
    expect(rpc.lastParams('help.page.get'), {'id': 'book/trade/trade-1'});
  });

  testWidgets('a long page comes in parts, each asked from the `next` of the '
      'one before; a rule far down is shown from the contents', (tester) async {
    final rpc = standardRpc();
    final fake = sampleBook(partLines: 40, rules: 60)..install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
    );
    final lines = tradeRules(60).split('\n').length;
    expect(fake.requestedParts['book/trade/trade-1'], [
      for (var from = 0; from < lines; from += 40) from,
    ]);
    final help = app.harness(HelpPageHarness.kind);
    // The list is lazy: the last rule is not built until it is shown.
    expect(help.book.showsHeadingInView('trade/rule-60'), isFalse);
    await help.contents.openHeading('traderule-60');
    expect(help.book.showsHeadingInView('trade/rule-60'), isTrue);
    expect(help.book.scrolled, greaterThan(1000));
    // It stays on the same page, with no new address and no new calls.
    expect(app.location, _part);
    // Home and End go to the start and the very end of the lazy list.
    await help.keys.home();
    expect(help.book.scrolled, 0);
    await help.keys.end();
    expect(help.book.showsHeadingInView('trade/rule-60'), isTrue);
    expect(help.book.atEnd, isTrue);
  });

  testWidgets('links: a rule of the page scrolls to it, a norm opens in the '
      'browser, a YAML case is text without a link, the area opens its page; '
      'Назад and Вперед', (tester) async {
    final rpc = standardRpc();
    sampleBook(rules: 30).install(rpc);
    final opener = FakeUrlOpener();
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
      overrides: [opener.override],
    );
    final help = app.harness(HelpPageHarness.kind);
    final book = help.book;
    expect(book.hasSpan('spec/cases/trade/rule-1.yaml'), isTrue);
    expect(book.isLink('spec/cases/trade/rule-1.yaml'), isFalse);

    await book.openLink('правило 2');
    expect(book.showsHeadingInView('trade/rule-2'), isTrue);

    await book.openLink('https://zakon.rada.gov.ua/laws/show/2755-17');
    expect(opener.opened, ['https://zakon.rada.gov.ua/laws/show/2755-17']);

    final rule2 = help.book;
    await rule2.openLink('Торгівля');
    expect(app.location, '/help/book/trade');
    expect(help.book.frame.title, 'Торгівля і розрахунки з контрагентами');
    expect(help.forwardButton.isEnabled, isFalse);

    await help.back();
    expect(app.location, _part);
    expect(help.forwardButton.isEnabled, isTrue);
    await help.forward();
    expect(app.location, '/help/book/trade');
    // A rule in the table of the area opens its part at that rule.
    await help.book.openLink('trade/rule-2');
    expect(app.location, '$_part?anchor=traderule-2');
    expect(help.book.showsHeadingInView('trade/rule-2'), isTrue);
    await help.backButton.tap();
    expect(app.location, '/help/book/trade');
  });

  testWidgets('a fragment of a search hit on the open page opens it at its '
      'rule over the results; Esc returns to the same results, the next hit '
      'opens without typing again', (tester) async {
    final rpc = standardRpc();
    final fake = sampleBook(rules: 60)
      ..found['аванс покупця'] = [
        bookHit(
          'book/trade/trade-1',
          'Торгівля, частина 1 з 1',
          score: 2,
          excerpt: 'Правило 50: **аванс** **покупця** 1 200,00',
          heading: '`trade/rule-50`',
          anchor: 'traderule-50',
        ),
        bookHit(
          'book/trade',
          'Торгівля і розрахунки з контрагентами',
          score: 1,
          excerpt: '**Аванс** **покупця**',
        ),
      ];
    fake.install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('аванс покупця');
    await help.results.openFragment('book/trade/trade-1');
    expect(app.location, '$_part?anchor=traderule-50');
    expect(help.book.showsHeadingInView('trade/rule-50'), isTrue);
    await help.escape();
    expect(app.location, _part);
    expect(help.results.hitIds, ['book/trade/trade-1', 'book/trade']);
    expect(help.searchField.text, contains('аванс покупця'));
    // The next hit: no new search.
    final searches = rpc.count('help.search');
    await help.results.hit('book/trade').heading.tap();
    expect(app.location, '/help/book/trade');
    await help.back();
    expect(help.results.hitIds, ['book/trade/trade-1', 'book/trade']);
    expect(rpc.count('help.search'), searches);
  });

  testWidgets('the links between the pages are links even when the list of '
      'the book comes after the page', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final list = rpc.handlerOf('help.page.list')!;
    rpc.on('help.page.list', (p) async {
      await Future<void>.delayed(const Duration(milliseconds: 500));
      return list(p);
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
    );
    final book = app.harness(HelpPageHarness.kind).book;
    expect(book.isLink('Торгівля'), isTrue);
    expect(book.isLink('spec/cases/trade/rule-1.yaml'), isFalse);
  });

  testWidgets('a part that fails: what came stays, with «Повторити»; the '
      'retry reads the page again', (tester) async {
    final rpc = standardRpc();
    sampleBook(partLines: 30, rules: 10).install(rpc);
    final serve = rpc.handlerOf('help.page.get')!;
    var failing = true;
    rpc.on('help.page.get', (p) {
      if (failing && p['from'] != null) {
        throw const RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер обліку недоступний',
        );
      }
      return serve(p);
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
    );
    final book = app.harness(HelpPageHarness.kind).book;
    expect(book, showsText('trade/rule-1'));
    expect(
      book.partError,
      showsTextContaining('Сторінку завантажено не до кінця'),
    );
    failing = false;
    await book.retryPart();
    expect(book.partError.exists, isFalse);
    await app
        .harness(HelpPageHarness.kind)
        .contents
        .openHeading('traderule-10');
    expect(book.showsHeadingInView('trade/rule-10'), isTrue);
  });

  testWidgets('an unknown page of the book: the message of the server', (
    tester,
  ) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/book/nope',
      help: FakeHelpSource(),
    );
    expect(
      app.harness(HelpPageHarness.kind).book,
      showsTextContaining('Сторінку довідки «book/nope» не знайдено'),
    );
  });

  testWidgets('on a phone the page of rules takes the width; its table '
      'scrolls sideways, not the page', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
      window: WindowSize.phone,
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.book.rect.width, WindowSize.phone.width);
    expect(help.book.sidewaysTables, greaterThanOrEqualTo(1));
    await help.contentsButton.touch();
    expect(help.contents.page('book/trade/trade-1'), isShown);
    await help.contents.page('book/vat').touch();
    expect(app.location, '/help/book/vat');
    expect(help.book, showsTextContaining('Податкові накладні'));
  });

  testWidgets('without the mouse: Tab walks the buttons and links of the '
      'text in the order of reading, Enter copies the rule, opens the norm '
      'in the browser, opens the area in the help; past the last one the '
      'keyboard goes on', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final opener = FakeUrlOpener();
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
      overrides: [opener.override],
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.pageHasFocus, isTrue);
    expect(help.readerTarget, isNull);
    await help.tab();
    expect(help.readerTarget, 'book-copy-traderule-1');
    await help.keys.enter();
    final rule = clipboard.copied.single;
    expect(
      rule,
      startsWith('trade/rule-1\n\nПравило 1: аванс покупця 1 200,00'),
    );
    // Each row of the table is a line, with its cells separated by tabs.
    expect(rule, contains('311\tПоточний рахунок\t681\t'));
    expect(rule, isNot(contains('Правило 2')));
    expect(rule, isNot(contains('|')));
    await help.tab();
    expect(help.readerTarget, 'https://zakon.rada.gov.ua/laws/show/2755-17');
    await help.keys.enter();
    expect(opener.opened, ['https://zakon.rada.gov.ua/laws/show/2755-17']);
    await help.shiftTab();
    expect(help.readerTarget, 'book-copy-traderule-1');
    await help.tab();
    await help.tab();
    expect(help.readerTarget, 'Торгівля');
    await help.keys.enter();
    expect(app.location, '/help/book/trade');
    // The keyboard is in the text of the new page.
    expect(help.pageHasFocus, isTrue);
    await help.back();
    expect(app.location, _part);
    // «Назад» keeps the position: Tab continues after the followed link (the
    // next rule, its button, its norm, the area again, the last link), and the
    // next Tab leaves the text.
    for (var i = 0; i < 5; i++) {
      await help.tab();
    }
    expect(help.readerTarget, 'правило 3');
    expect(help.pageHasFocus, isTrue);
    await help.tab();
    expect(help.pageHasFocus, isFalse);
  });

  testWidgets('Ctrl+A, Ctrl+C copies the whole page as text — every part, '
      'not only what is built; Ctrl+Shift+C — the rule the reader is at', (
    tester,
  ) async {
    final rpc = standardRpc();
    sampleBook(partLines: 40, rules: 60).install(rpc);
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.copyPage();
    final page = clipboard.copied.last;
    expect(page, contains('Правило 1: аванс'));
    expect(page, contains('Правило 60: аванс'));
    expect(page, contains('trade/rule-30\n\nПравило 30: аванс'));
    expect(page, contains('Дт\tСубконто Дт\tКт\tСубконто Кт\tСума'));
    expect(page, isNot(contains('**')));
    expect(app.screen, showsTextContaining('Скопійовано сторінку'));
    await help.contents.openHeading('traderule-40');
    await help.copyRule();
    final rule = clipboard.copied.last;
    expect(rule, startsWith('trade/rule-40'));
    expect(rule, isNot(contains('Правило 41')));
  });

  testWidgets('← → move a wide table in the view sideways', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
      window: const Size(700, 900),
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.book.fitsWidth(700), isTrue);
    expect(help.book.tableScrolled, 0);
    await help.keys.arrowRight();
    expect(help.book.tableScrolled, greaterThan(0));
    await help.keys.arrowLeft();
    expect(help.book.tableScrolled, 0);
  });

  testWidgets('before the login a page of the book asks nothing: the line '
      'and «Увійти»; after the login the page reads itself', (tester) async {
    final rpc = withAuth(standardRpc());
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.legacyLastBase: baseId,
        AuthStoreKeys.legacyLastUser(baseId): olegId,
      },
    );
    final book = app.harness(HelpPageHarness.kind).book;
    expect(book.signedOut, showsText(bookSignedOutMessage));
    expect(book.frame.title, 'Облікові правила');
    expect(book.frame.subtitle, isNull);
    expect(rpc.count('help.page.get'), 0);
    expect(rpc.count('help.page.list'), 0);
    expect(rpc.count('help.search'), 0);
    await book.signInButton.tap();
    expect(app.location, startsWith('/login'));
    await app.login.password.enterText('secret1');
    await app.login.keys.enter();
    expect(app.location, _part);
    final after = app.harness(HelpPageHarness.kind).book;
    expect(after, showsText('trade/rule-1'));
    expect(rpc.count('help.page.get'), greaterThan(0));
  });

  testWidgets('a rule headed by its name in words, its code on a line under '
      'it: the contents, the anchors, the links and «Копіювати правило» work '
      'from the answer of the server alone', (tester) async {
    final rpc = standardRpc();
    final clipboard = ClipboardCapture(tester);
    FakeBook({
      bookRootId: (
        title: 'Книга облікових правил',
        parent: null,
        markdown: '# Книга облікових правил\n\n[Торгівля](trade.md)\n',
      ),
      'book/trade': (
        title: 'Торгівля',
        parent: bookRootId,
        markdown:
            '# Торгівля\n\n## Правила\n\n'
            '[Залік авансу покупця](trade/trade-1.md#залік-авансу-покупця)\n',
      ),
      'book/trade/trade-1': (
        title: 'Торгівля — частина 1 з 1',
        parent: 'book/trade',
        markdown:
            '# Торгівля — частина 1 з 1\n\n'
            '## Реалізація з передоплатою\n\nКод: trade/sale-prepaid\n\n'
            'Дт 361 Кт 701 1 200,00.\n\n'
            '## Залік авансу покупця\n\nКод: trade/advance-offset\n\n'
            'Дт 681 Кт 361 1 200,00.\n',
      ),
    }).install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/book/trade',
      help: FakeHelpSource(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.book.openLink('Залік авансу покупця');
    expect(Uri.decodeFull(app.location), '$_part?anchor=залік-авансу-покупця');
    expect(help.book.showsHeadingInView('Залік авансу покупця'), isTrue);
    expect(
      help.contents.heading('реалізація-з-передоплатою'),
      showsText('Реалізація з передоплатою'),
    );
    await help.book.copyRule('залік-авансу-покупця').tap();
    expect(
      clipboard.copied.single,
      'Залік авансу покупця\n\nКод: trade/advance-offset\n\n'
      'Дт 681 Кт 361 1 200,00.',
    );
  });

  testWidgets('without a place Shift+Tab takes the last target in the view; '
      'after End — the last link of the page; after PgDn the place is '
      'forgotten and Tab starts in the view', (tester) async {
    final rpc = standardRpc();
    sampleBook(rules: 40).install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
      window: const Size(1280, 700),
    );
    final help = app.harness(HelpPageHarness.kind);
    // At the top of the page, Shift+Tab goes to the last target of the view,
    // not out of the text.
    await help.shiftTab();
    expect(help.pageHasFocus, isTrue);
    expect(help.readerTarget, isNotNull);
    // End goes to the end of the page, and Shift+Tab to the last link of the
    // page.
    await help.keys.end();
    await help.shiftTab();
    expect(help.readerTarget, 'правило 41');
    expect(help.book.showsHeadingInView('trade/rule-40'), isTrue);
    // Home, then Tab goes to the first target; PgDn ×3 and Tab go to a target
    // in the view, not the one after the first.
    await help.keys.home();
    await help.tab();
    expect(help.readerTarget, 'book-copy-traderule-1');
    for (var i = 0; i < 3; i++) {
      await help.keys.pageDown();
    }
    final scrolled = help.book.scrolled;
    expect(scrolled, greaterThan(1000));
    await help.tab();
    expect(help.readerTarget, isNotNull);
    // Tab stood in the view: the page did not go back to the first rule.
    expect(help.book.scrolled, greaterThanOrEqualTo(scrolled - 1));
    expect(help.book.showsHeadingInView('trade/rule-1'), isFalse);
  });

  testWidgets('a link that wraps onto the next line is framed line by line, '
      'without the text before it', (tester) async {
    final rpc = standardRpc();
    FakeBook({
      bookRootId: (title: 'Книга', parent: null, markdown: '# Книга\n'),
      'book/a': (
        title: 'Ділянка',
        parent: bookRootId,
        markdown:
            '# Ділянка\n\n'
            'Норма: '
            '[посилання на першоджерело норми, що не вміщається в рядок і '
            'переноситься на наступний](https://zakon.rada.gov.ua/laws/show/2755-17)'
            ' — і текст після нього.\n',
      ),
    }).install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/book/a',
      help: FakeHelpSource(),
      window: const Size(700, 900),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.tab();
    final frames = help.readerFrames;
    expect(frames.length, greaterThanOrEqualTo(2));
    // Each frame is one line.
    for (final f in frames) {
      expect(f.height, lessThan(40));
    }
    // The first line of the link starts after the text before it.
    expect(frames.first.left, greaterThan(50));
    expect(frames.last.top, greaterThan(frames.first.top));
  });

  testWidgets('Ctrl+Shift+C lights the rule copied and names it; the message '
      'replaces the one before', (tester) async {
    final rpc = standardRpc();
    sampleBook(rules: 3).install(rpc);
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(
      tester,
      rpc,
      location: _part,
      help: FakeHelpSource(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.copyPage();
    expect(app.screen, showsTextContaining('Скопійовано сторінку'));
    await help.copyRule();
    expect(clipboard.copied.last, startsWith('trade/rule-1'));
    expect(help.book.litHeadings, ['trade/rule-1']);
    expect(
      app.screen,
      showsTextContaining('Скопійовано правило «trade/rule-1»'),
    );
    expect(app.screen, hidesTextContaining('Скопійовано сторінку'));
    await help.pump(const Duration(seconds: 2));
    await help.settle();
    expect(help.book.litHeadings, isEmpty);
    // With the Tab focus frame on the button of the second rule, Ctrl+Shift+C
    // copies that rule, not the one at the top of the view.
    for (var i = 0; i < 5; i++) {
      await help.tab();
    }
    expect(help.readerTarget, 'book-copy-traderule-2');
    await help.copyRule();
    expect(clipboard.copied.last, startsWith('trade/rule-2'));
    expect(help.book.litHeadings, ['trade/rule-2']);
  });

  group('«Назад» of the help after П3а', () {
    testWidgets('a part of an area opened by its address: one «←» of the '
        'frame, it goes up — the area, the book, the help — and the help '
        'itself has none', (tester) async {
      final rpc = standardRpc();
      sampleBook().install(rpc);
      final app = await pumpApp(
        tester,
        rpc,
        location: _part,
        help: FakeHelpSource({'about': '---\nid: about\ntitle: Про\n---\n'}),
      );
      final help = app.harness(HelpPageHarness.kind);
      expect(help.backButtons, 1);
      await help.backButton.tap();
      expect(app.location, '/help/book/trade');
      expect(help.backButtons, 1);
      await help.backButton.tap();
      expect(app.location, '/help/book');
      await help.backButton.tap();
      expect(app.location, '/help');
      expect(help.backButtons, 0);
      // Alt+→ goes forward again.
      await help.forward();
      expect(app.location, '/help/book');
    });

    testWidgets('pages opened one from another: Esc, «←» and Alt+← each go '
        'one step back — never two; the system «назад» goes the same way', (
      tester,
    ) async {
      final rpc = standardRpc();
      sampleBook().install(rpc);
      final app = await pumpApp(
        tester,
        rpc,
        location: '/help/book',
        help: FakeHelpSource({'about': '---\nid: about\ntitle: Про\n---\n'}),
      );
      final help = app.harness(HelpPageHarness.kind);
      await help.contents.open('book/trade');
      await help.contents.open('book/trade/trade-1');
      await help.contents.open('book/vat');
      expect(app.location, '/help/book/vat');
      expect(help.backButtons, 1);
      await help.escape();
      expect(app.location, _part);
      await help.back();
      expect(app.location, '/help/book/trade');
      await app.screen.first(PageBackKeysHarness.kind).systemBack();
      expect(app.location, '/help/book');
    });

    testWidgets('Esc in the search field closes the search, not the page; Esc '
        'on a page opened from the results returns to them with the same '
        'hit under the keyboard, once', (tester) async {
      final rpc = standardRpc();
      final book = sampleBook(rules: 3)
        ..found['аванс'] = [
          bookHit('book/trade', 'Торгівля', score: 2, excerpt: '**Аванс**'),
          bookHit('book/vat', 'ПДВ', score: 1, excerpt: '**Аванс**'),
        ];
      book.install(rpc);
      final app = await pumpApp(
        tester,
        rpc,
        location: _part,
        help: FakeHelpSource({'about': '---\nid: about\ntitle: Про\n---\n'}),
      );
      final help = app.harness(HelpPageHarness.kind);
      await help.searchByKey();
      await help.search('аванс');
      expect(help.results.exists, isTrue);
      await help.escape();
      expect(help.results.exists, isFalse);
      expect(app.location, _part);
      await help.searchByKey();
      await help.search('аванс');
      await help.keys.arrowDown();
      expect(help.results.hit('book/trade').hasFocus, isTrue);
      await help.keys.arrowDown();
      await help.keys.enter();
      expect(app.location, '/help/book/trade');
      await help.escape();
      expect(app.location, _part);
      expect(help.results.exists, isTrue);
      expect(help.results.hit('book/trade').hasFocus, isTrue);
    });

    testWidgets('on a phone the frame shows one «←»', (tester) async {
      final rpc = standardRpc();
      sampleBook().install(rpc);
      final app = await pumpApp(
        tester,
        rpc,
        location: _part,
        help: FakeHelpSource(),
        window: WindowSize.phone,
      );
      expect(app.harness(HelpPageHarness.kind).backButtons, 1);
    });
  });
}
