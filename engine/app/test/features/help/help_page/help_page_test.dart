import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_help.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'help_page_harness.dart';

const about = '''---
id: about
title: Про тестову версію
order: 0
status: ready
keywords: [тестування, помилки]
---

## Що це

Тестова версія для бухгалтерів.
''';

const sales = '''---
id: sales
title: Продаж
section: sales
order: 30
status: partial
modules: [trade]
keywords: [реалізація, накладна, аванс]
---

## Призначення

Продаж товарів і послуг.

## Документи

### Реалізація товарів і послуг {#doc-trade.sales_invoice}

Податкова накладна складається за першою подією.

<!-- auto:documents -->

## Як перевірити результат

1. Реалізація на 1 440,00.
''';

const vat = '''---
id: vat
title: ПДВ
section: vat
order: 120
status: planned
keywords: [податкова накладна, ЄРПН, СЕА]
---

### Податкова накладна {#doc-vat.tax_invoice}

Накладна реєструється в ЄРПН.
''';

FakeHelpSource helpPages() =>
    FakeHelpSource({'about': about, 'sales': sales, 'vat': vat});

void main() {
  testWidgets('on a phone the contents and the page take the width in turn: '
      '«Зміст» opens the contents, a page closes them; the search stays on '
      'top', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      help: helpPages(),
      location: '/help',
      window: WindowSize.phone,
    );
    final help = app.harness(HelpPageHarness.kind);
    // `/help` without a page opens with the contents.
    expect(help.pageEntry('sales'), isShown);
    expect(help, isNot(showsText('Тестова версія для бухгалтерів.')));
    await help.pageEntry('sales').touch();
    expect(app.location, startsWith('/help/sales'));
    expect(help, showsText('Продаж товарів і послуг.'));
    expect(help.pageEntry('sales'), isNotShown);
    await help.contentsButton.touch();
    expect(help.pageEntry('vat'), isShown);
    await help.search('ЄРПН');
    expect(help.hit('vat'), isShown);
    await help.openHit('vat');
    expect(app.location, startsWith('/help/vat'));
    expect(help, showsText('Накладна реєструється в ЄРПН.'));
  });

  testWidgets('«⋮ → Можливості програми» opens the first page; contents '
      'show status badges', (tester) async {
    final app = await pumpApp(tester, standardRpc(), help: helpPages());
    await app.shell.openHelp();
    // On «Головне» there is no page of the section: the first page opens.
    expect(app.location, startsWith('/help'));
    final help = app.harness(HelpPageHarness.kind);
    expect(help, showsText('Про тестову версію', times: null));
    expect(help, showsText('Тестова версія для бухгалтерів.'));
    expect(help, showsText('Частково'));
    expect(help, showsText('Заплановано'));
  });

  testWidgets('«Можливості розділу» opens the page of the section with '
      'the automatic appendix', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/section/sales',
      help: helpPages(),
    );
    await app.screen.button(const Key('section-help')).tap();
    expect(app.location, '/help/sales?section=sales');
    final help = app.harness(HelpPageHarness.kind);
    expect(help, showsText('Реалізація товарів і послуг', times: null));
    // Table of contents of the open page.
    expect(help.tocEntry('doc-trade.sales_invoice'), isShown);
    // <!-- auto:documents --> became a table from meta.documentTypes.
    expect(help, showsTextContaining('Документи модуля'));
  });

  testWidgets('F1 on a journal opens the anchor of the document type', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('doc.list', page(const []));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=trade.sales_invoice',
      help: helpPages(),
    );
    await app.screen.keys.help();
    expect(
      app.location,
      '/help/sales?anchor=doc-trade.sales_invoice&section=sales',
    );
    expect(app.harness(HelpPageHarness.kind), showsText('Продаж', times: null));
  });

  testWidgets('search: «ПН» finds ПДВ before Продаж, a hit opens the page', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help',
      help: helpPages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.search('ПН');
    expect(help, showsText('Пошук: ПН'));
    expect(help.page.title, 'Пошук: ПН');
    expect(help.hit('vat').rect.top, lessThan(help.hit('sales').rect.top));
    expect(help.hit('about'), isNotShown);
    await help.openHit('vat');
    expect(app.location, '/help/vat');
    expect(help, showsText('Накладна реєструється в ЄРПН.'));
  });

  testWidgets('the palette offers help pages and document anchors', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), help: helpPages());
    // The index loads on the first use.
    await app.shell.openHelp();
    await app.shell.paletteButton.tap();
    final palette = app.shell.palette;
    await palette.search('довідка податкова');
    await palette.run('Довідка: Податкова накладна');
    expect(app.location, '/help/vat?anchor=doc-vat.tax_invoice');
  });

  testWidgets('a file-style id of the server (`03-sales`) opens the page', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/03-sales',
      help: helpPages(),
    );
    expect(
      app.harness(HelpPageHarness.kind),
      showsText('Продаж товарів і послуг.'),
    );
  });

  testWidgets('an older server without /help gets a clear message', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help',
      help: MissingHelpSource(),
    );
    expect(
      app.screen,
      showsTextContaining('Цей сервер ще не віддає «Можливості програми»'),
    );
  });

  testWidgets(
    'a page of «Можливості програми» without the mouse: Tab to its '
    'link, Enter opens the page, Esc back; Ctrl+A, Ctrl+C copies it as text',
    (tester) async {
      final clipboard = ClipboardCapture(tester);
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/help/about',
        help: FakeHelpSource({
          'about':
              '---\nid: about\ntitle: Про тестову версію\norder: 0\n---\n\n'
              '## Що це\n\nТестова версія. Продаж — на сторінці '
              '[Продаж](03-sales.md).\n\n| Що | Де |\n|---|---|\n'
              '| ПН | ПДВ |\n',
          'sales': sales,
        }),
      );
      final help = app.harness(HelpPageHarness.kind);
      await help.tab();
      expect(help.readerTarget, 'Продаж');
      await help.keys.enter();
      expect(app.location, '/help/sales');
      expect(help.pageHasFocus, isTrue);
      await help.escape();
      expect(app.location, '/help/about');
      await help.copyPage();
      expect(
        clipboard.copied.last,
        'Що це\n\nТестова версія. Продаж — на сторінці Продаж.\n\n'
        'Що\tДе\nПН\tПДВ',
      );
    },
  );

  group('the section the reader stands in', () {
    String longPage() {
      String filler(String name, [int n = 14]) =>
          [for (var i = 0; i < n; i++) '$name: абзац $i про облік і звітність.']
              .join('\n\n');
      return '---\nid: about\ntitle: Про тестову версію\norder: 0\n---\n\n'
          '## Перший\n\n${filler('Перший')}\n\n'
          '## Другий\n\n${filler('Другий')}\n\n'
          // Longer than the window: at the end of the page its heading is
          // above the top of the view.
          '### Підрозділ\n\n${filler('Підрозділ', 50)}\n\n'
          '## Останній\n\nКороткий кінець.\n';
    }

    testWidgets('the last heading that came up to the top of the page has '
        'the fill in the contents; it follows the scrolling', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/help/about',
        help: FakeHelpSource({'about': longPage()}),
      );
      final help = app.harness(HelpPageHarness.kind);
      expect(help.contents.currentHeading, 'перший');
      await help.keys.pageDown();
      await help.keys.pageDown();
      expect(help.contents.currentHeading, isNot('перший'));
      await help.keys.press(LogicalKeyboardKey.end);
      // At the end of the page, «Останній» is too short to scroll up to the
      // top, so the current section is the one above it.
      expect(help.contents.currentHeading, 'підрозділ');
      await help.keys.press(LogicalKeyboardKey.home);
      expect(help.contents.currentHeading, 'перший');
    });

    testWidgets('a click on a heading of the contents makes its section the '
        'current one at once — even at the end of the page; scrolling by '
        'hand gives it back to the top of the view', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/help/about',
        help: FakeHelpSource({'about': longPage()}),
      );
      final help = app.harness(HelpPageHarness.kind);
      await help.contents.openHeading('останній');
      expect(help.contents.currentHeading, 'останній');
      await help.contents.openHeading('другий');
      expect(help.contents.currentHeading, 'другий');
      await help.contents.openHeading('останній');
      expect(help.contents.currentHeading, 'останній');
      // F6 moves into the text, ↑ scrolls by hand, and the heading at the top
      // of the view is current again.
      await help.switchPane();
      if (!help.pageHasFocus) await help.switchPane();
      await help.keys.arrowUp();
      expect(help.contents.currentHeading, 'підрозділ');
    });
  });

  testWidgets('long contents glide to the heading of the section the '
      'reader stands in (DsDuration.scroll); the keyboard stays in the text', (
    tester,
  ) async {
    final page = StringBuffer(
      '---\nid: about\ntitle: Про тестову версію\norder: 0\n---\n\n',
    );
    // Far more headings than the contents show at once.
    for (var i = 0; i < 120; i++) {
      page.write('## Розділ $i\n\nАбзац розділу $i про облік.\n\n');
    }
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/about',
      help: FakeHelpSource({'about': page.toString()}),
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.pageHasFocus, isTrue);
    expect(help.contents.heading('розділ-0').isVisible, isTrue);
    expect(help.contents.heading('розділ-119').isVisible, isFalse);
    await help.keys.press(LogicalKeyboardKey.end);
    // The last heading that came up to the top (the short sections at the
    // end do not): far down the contents, which moved to it.
    final current = help.contents.currentHeading;
    expect(current, isNotNull);
    expect(current, isNot('розділ-0'));
    expect(help.contents.heading(current!).isVisible, isTrue);
    expect(help.contents.heading('розділ-0').isVisible, isFalse);
    expect(help.pageHasFocus, isTrue);
    // Back to the top: the contents move smoothly, not in one frame.
    HarnessSettle.oneFrame();
    await help.keys.press(LogicalKeyboardKey.home);
    await tester.pump(const Duration(milliseconds: 16));
    await tester.pump(const Duration(milliseconds: 16));
    expect(help.contents.currentHeading, 'розділ-0');
    expect(help.contents.heading('розділ-0').isVisible, isFalse);
    await tester.pumpAndSettle();
    expect(help.contents.heading('розділ-0').isVisible, isTrue);
    expect(help.pageHasFocus, isTrue);
  });

  testWidgets('the status of a page is in the contents, not under its title', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/sales',
      help: helpPages(),
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.page.title, 'Продаж');
    expect(help.page.subtitle, isNull);
    expect(help.contents, showsText('Частково'));
  });

  testWidgets('the help is of no section: `/help?q=281` keeps the section '
      'the user came from, though «Можливості програми» of '
      '«Адміністрування» opens `/help` (0.18.0, п. 5)', (tester) async {
    JsonMap section(String code, int order, List<JsonMap> items) => {
      'code': code,
      'label': 'Розділ $code',
      'order': order,
      'groups': [
        {'code': 'g', 'label': 'Група', 'items': items},
      ],
    };
    final rpc = standardRpc()
      ..onValue('meta.sections', [
        section('main', 1, []),
        section('sales', 2, [
          {'kind': 'DOCUMENT', 'code': 'trade.sales_invoice', 'label': 'Р'},
        ]),
        section('admin', 15, [
          {
            'kind': 'PROCESSOR',
            'code': 'admin.help',
            'label': 'Можливості програми',
            'route': '/help',
          },
        ]),
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/section/sales',
      help: helpPages(),
    );
    expect(app.screen.sideNavigation.selected, 'sales');
    // The address is typed in the browser; then a page of the help is opened by
    // its address.
    await app.typeAddress('/help?q=281');
    expect(app.location, startsWith('/help'));
    expect(app.screen.sideNavigation.selected, 'sales');
    await app.typeAddress('/help/vat');
    expect(app.screen.sideNavigation.selected, 'sales');
  });
}
