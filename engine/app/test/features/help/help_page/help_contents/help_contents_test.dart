import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/help/help_book.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_book.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_auth.dart';
import '../../../../support/test_app.dart';
import '../help_page_harness.dart';
import '../help_page_test.dart' show helpPages;

void main() {
  testWidgets('one contents of two parts: «Можливості програми» with their '
      'status and «Облікові правила» with the areas; the parts of an area '
      'show under it once it is open', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: helpPages(),
    );
    final contents = app.harness(HelpPageHarness.kind).contents;
    expect(contents.part('features'), showsText('Можливості програми'));
    expect(contents.part('book'), showsText('Облікові правила'));
    expect(contents.page('sales'), showsText('Частково'));
    expect(contents.page('book'), showsText('Книга облікових правил'));
    expect(
      contents.page('book/trade'),
      showsText('Торгівля і розрахунки з контрагентами'),
    );
    expect(contents.page('book/vat'), isShown);
    // The parts of an area appear only under the open area.
    expect(contents.page('book/trade/trade-1'), isNotShown);
    await contents.open('book/trade');
    expect(app.location, '/help/book/trade');
    // Under its area the part is named without the area.
    expect(
      contents.page('book/trade/trade-1'),
      showsText('Торгівля, частина 1 з 1'),
    );
    // The headings of the open page are shown.
    expect(contents.heading('правила'), isShown);
    await contents.open('book/trade/trade-1');
    expect(app.location, '/help/book/trade/trade-1');
    expect(contents.heading('traderule-1'), showsText('trade/rule-1'));
  });

  testWidgets('a part folds by its title and unfolds again', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: helpPages(),
    );
    final contents = app.harness(HelpPageHarness.kind).contents;
    await contents.part('features').tap();
    expect(contents.page('sales'), isNotShown);
    expect(contents.page('book/trade'), isShown);
    await contents.part('features').tap();
    expect(contents.page('sales'), isShown);
  });

  testWidgets('before the login the book is not asked for: the contents are '
      '«Можливості програми» alone, no line about the book', (tester) async {
    final rpc = withAuth(standardRpc());
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: helpPages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.contents.bookNote, isNotShown);
    expect(help.contents.part('book'), isNotShown);
    expect(help.contents.part('features'), isShown);
    expect(help, showsText('Продаж товарів і послуг.'));
    expect(rpc.count('help.page.list'), 0);
  });

  testWidgets('an older server and a build without the book (the open '
      'build): «Можливості програми» alone, no part of the book', (
    tester,
  ) async {
    // An older server: no `help.page.list` (FakeRpc answers -32601).
    var app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/sales',
      help: helpPages(),
    );
    var contents = app.harness(HelpPageHarness.kind).contents;
    expect(contents.bookNote, isNotShown);
    expect(contents.part('book'), isNotShown);

    final rpc = standardRpc()
      ..onValue('help.page.list', {'pages': <Object?>[]});
    app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: helpPages(),
    );
    contents = app.harness(HelpPageHarness.kind).contents;
    expect(contents.bookNote, isNotShown);
    expect(contents.part('book'), isNotShown);
    expect(contents.part('features'), isShown);
  });

  testWidgets('a failure of the list of the book: «Повторити» reads it again', (
    tester,
  ) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final list = rpc.handlerOf('help.page.list')!;
    var failing = true;
    rpc.on('help.page.list', (p) {
      if (failing) {
        throw const RpcException(
          code: RpcErrorCode.internalError,
          message: 'Помилка сервера',
        );
      }
      return list(p);
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: helpPages(),
    );
    final contents = app.harness(HelpPageHarness.kind).contents;
    expect(contents.bookNote, showsText('Облікові правила не завантажено.'));
    failing = false;
    await contents.bookNote.first(ButtonHarness.kind).tap();
    expect(contents.page('book/trade'), isShown);
  });

  testWidgets('keys: F6 into the contents on the open page, ↓ to the next '
      'entry, Enter opens it; F6 back into the page', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/book/trade',
      help: helpPages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.pageHasFocus, isTrue);
    await help.switchPane();
    expect(help.contents.page('book/trade').hasFocus, isTrue);
    await help.keys.arrowDown();
    // Under the open area: its headings, then its part.
    expect(help.contents.heading('правила').hasFocus, isTrue);
    await help.keys.arrowDown();
    expect(help.contents.page('book/trade/trade-1').hasFocus, isTrue);
    await help.keys.enter();
    expect(app.location, '/help/book/trade/trade-1');
    expect(help.pageHasFocus, isTrue);
    await help.switchPane();
    expect(help.contentsHaveFocus, isTrue);
    await help.switchPane();
    expect(help.pageHasFocus, isTrue);
  });

  testWidgets('on a phone: /help opens with the contents of both parts in the '
      'whole width, an area opens its page in the whole width, «Зміст» shows '
      'the contents again with the parts of the area', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help',
      help: helpPages(),
      window: WindowSize.phone,
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.contents.rect.width, WindowSize.phone.width);
    expect(help.contents.page('sales'), isShown);
    await help.contents.page('book/trade').ensureVisible();
    await help.contents.page('book/trade').touch();
    expect(app.location, '/help/book/trade');
    expect(help.contents.exists, isFalse);
    expect(help.book.rect.width, WindowSize.phone.width);
    expect(help.book.frame.title, 'Торгівля і розрахунки з контрагентами');
    await help.contentsButton.touch();
    expect(help.contents.page('book/trade/trade-1'), isShown);
    await help.contents.page('book/trade/trade-1').ensureVisible();
    await help.contents.page('book/trade/trade-1').touch();
    expect(app.location, '/help/book/trade/trade-1');
    expect(help.book, showsText('trade/rule-1'));
  });

  testWidgets('the parts of an area stand in the order of their numbers '
      'whatever order the list came in', (tester) async {
    final rpc = standardRpc();
    final pages = <String, FakeBookPage>{
      bookRootId: (title: 'Книга', parent: null, markdown: '# Книга\n'),
      'book/vat': (
        title: 'ПДВ',
        parent: bookRootId,
        markdown: '# ПДВ\n\nТекст.\n',
      ),
      // As the server lists them: 1, 10, 11, 12, 2 … 9.
      for (final n in [1, 10, 11, 12, 2, 3, 4, 5, 6, 7, 8, 9])
        'book/vat/vat-$n': (
          title: 'ПДВ — ПДВ, частина $n з 12',
          parent: 'book/vat',
          markdown: '# ПДВ — ПДВ, частина $n з 12\n\nТекст.\n',
        ),
      'book/vat/vat-derived': (
        title: 'ПДВ — ПДВ: наскрізні сценарії',
        parent: 'book/vat',
        markdown: '# ПДВ: наскрізні сценарії\n',
      ),
    };
    FakeBook(pages).install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/book/vat',
      help: helpPages(),
    );
    expect(
      app.harness(HelpPageHarness.kind).contents.pagesStartingWith('book/vat/'),
      [for (var n = 1; n <= 12; n++) 'book/vat/vat-$n', 'book/vat/vat-derived'],
    );
  });

  testWidgets('keys of the contents: End — the last entry, Home — the first, '
      'Ctrl+↓ — the title of the next part, PgDn — ten entries on; the title '
      'of a part has its own ink of the focus', (tester) async {
    final rpc = standardRpc();
    sampleBook().install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: helpPages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.switchPane();
    expect(help.contents.page('sales').hasFocus, isTrue);
    await help.keys.end();
    expect(help.contents.page('book/vat').hasFocus, isTrue);
    await help.keys.home();
    expect(help.contents.part('features').hasFocus, isTrue);
    expect(help.contents.partHasOwnInk('features'), isTrue);
    await help.keys.ctrl(LogicalKeyboardKey.arrowDown);
    expect(help.contents.part('book').hasFocus, isTrue);
    await help.keys.ctrl(LogicalKeyboardKey.arrowUp);
    expect(help.contents.part('features').hasFocus, isTrue);
    await help.keys.pageDown();
    expect(help.contents.part('features').hasFocus, isFalse);
    expect(help.contentsHaveFocus, isTrue);
  });

  testWidgets('a page of the book opened by its address: the contents are '
      'scrolled to its entry once the list of the book has come', (
    tester,
  ) async {
    final rpc = standardRpc();
    final pages = <String, FakeBookPage>{
      bookRootId: (title: 'Книга', parent: null, markdown: '# Книга\n'),
      for (var n = 1; n <= 30; n++)
        'book/a$n': (
          title: 'Ділянка $n',
          parent: bookRootId,
          markdown: '# Ділянка $n\n\nТекст.\n',
        ),
    };
    FakeBook(pages).install(rpc);
    final list = rpc.handlerOf('help.page.list')!;
    rpc.on('help.page.list', (p) async {
      await Future<void>.delayed(const Duration(milliseconds: 300));
      return list(p);
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/book/a30',
      help: helpPages(),
      window: const Size(1280, 700),
    );
    // The list of the book is still on its way when the page has settled.
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(
      app.harness(HelpPageHarness.kind).contents.showsInView('book/a30'),
      isTrue,
    );
  });

  testWidgets('every move of the keyboard in contents longer than the window '
      'shows the entry it lands on whole: Ctrl+↓, End, Home, PgDn, Ctrl+↑, '
      '↓', (tester) async {
    final rpc = standardRpc();
    FakeBook({
      bookRootId: (title: 'Книга', parent: null, markdown: '# Книга\n'),
      for (var n = 1; n <= 30; n++)
        'book/a$n': (
          title: 'Ділянка $n',
          parent: bookRootId,
          markdown: '# Ділянка $n\n\nТекст.\n',
        ),
    }).install(rpc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/help/sales',
      help: helpPages(),
      window: const Size(1280, 700),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.switchPane();
    expect(help.contents.focusedEntryInView, isTrue);
    await help.keys.ctrl(LogicalKeyboardKey.arrowDown);
    expect(help.contents.part('book').hasFocus, isTrue);
    expect(help.contents.focusedEntryInView, isTrue);
    await help.keys.end();
    expect(help.contents.page('book/a30').hasFocus, isTrue);
    expect(help.contents.focusedEntryInView, isTrue);
    await help.keys.home();
    expect(help.contents.part('features').hasFocus, isTrue);
    expect(help.contents.focusedEntryInView, isTrue);
    await help.keys.pageDown();
    expect(help.contents.focusedEntryInView, isTrue);
    await help.keys.pageDown();
    expect(help.contents.focusedEntryInView, isTrue);
    // Ctrl+↑ goes to the title of the part the keyboard is in, then to the one
    // before.
    await help.keys.ctrl(LogicalKeyboardKey.arrowUp);
    expect(help.contents.focusedEntryInView, isTrue);
    await help.keys.ctrl(LogicalKeyboardKey.arrowUp);
    expect(help.contents.part('features').hasFocus, isTrue);
    expect(help.contents.focusedEntryInView, isTrue);
    await help.keys.end();
    await help.keys.arrowUp();
    expect(help.contents.page('book/a29').hasFocus, isTrue);
    expect(help.contents.focusedEntryInView, isTrue);
  });
}
