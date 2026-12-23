import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/help/help_book.dart';
import 'package:oblik/features/help/help_models.dart';
import 'package:oblik/features/help/help_page/book_page_view/book_page_view.dart';
import 'package:oblik/features/help/help_page/help_page.dart';

void main() {
  group('anchors of the book', () {
    test('as the server and GitHub make them', () {
      // `anchor_of` of engine/crates/server/src/help/mod.rs: the links of
      // the book (`trade/trade-1.md#tradeadvance-accounts-sign-and-split`).
      expect(
        bookAnchorOf('`trade/advance-accounts-sign-and-split`'),
        'tradeadvance-accounts-sign-and-split',
      );
      expect(bookAnchorOf('Документи ділянки'), 'документи-ділянки');
      expect(
        bookAnchorOf('Інваріанти (правила цілісності)'),
        'інваріанти-правила-цілісності',
      );
      expect(bookAnchorOf('a / b - c'), 'a-b-c');
      expect(bookAnchorOf('sales_invoice 14.1.36'), 'sales_invoice-14136');
    });

    test('the blocks take the anchors of the server, a repeat gets -2', () {
      const md = '# Т\n\n## Правила\n\nА\n\n## Правила\n\nБ\n';
      final blocks = bookBlocks(md, const [
        HelpHeading(level: 1, text: 'Т', anchor: 'т'),
        HelpHeading(level: 2, text: 'Правила', anchor: 'правила'),
        HelpHeading(level: 2, text: 'Правила', anchor: 'правила-2'),
      ]);
      expect(
        [for (final b in blocks) b.heading?.anchor],
        ['т', 'правила', 'правила-2'],
      );
      // Without the headings of the server (a part before them).
      expect(
        [for (final b in bookBlocks(md, const [])) b.heading?.anchor],
        ['т', 'правила', 'правила-2'],
      );
    });
  });

  group('links of the book', () {
    bool known(String id) => const {
      'book',
      'book/trade',
      'book/trade/trade-1',
      'book/vat',
    }.contains(id);

    HelpLinkPage page(String from, String href) =>
        bookLinkTarget(from, href, known)! as HelpLinkPage;

    test('relative paths between its files', () {
      expect(page('book', 'trade.md').id, 'book/trade');
      expect(page('book/trade', 'trade/trade-1.md').id, 'book/trade/trade-1');
      final rule = page(
        'book/trade',
        'trade/trade-1.md#tradeadvance-accounts-sign-and-split',
      );
      expect(rule.id, 'book/trade/trade-1');
      expect(rule.anchor, 'tradeadvance-accounts-sign-and-split');
      expect(page('book/trade/trade-1', '../trade.md').id, 'book/trade');
      expect(page('book/trade/trade-1', '../vat.md#x').anchor, 'x');
      expect(page('book/vat', 'README.md').id, 'book');
    });

    test('files the program does not have are no links', () {
      expect(
        bookLinkTarget(
          'book/trade/trade-1',
          '../../../spec/cases/trade/x.yaml',
          known,
        ),
        isNull,
      );
      expect(
        bookLinkTarget('book/trade', '../dev/invariants.md', known),
        isNull,
      );
      expect(bookLinkTarget('book', 'reviews/README.md', known), isNull);
      expect(bookLinkTarget('book/trade', 'retail.md', known), isNull);
    });

    test('anchors and norms as on the pages of «Можливості програми»', () {
      expect(
        (bookLinkTarget('book/trade', '#правила', known)! as HelpLinkAnchor)
            .anchor,
        'правила',
      );
      expect(
        bookLinkTarget(
          'book/trade',
          'https://zakon.rada.gov.ua/laws/show/2755-17',
          known,
        ),
        isA<HelpLinkExternal>(),
      );
    });

    test('a link to a missing file becomes its text', () {
      expect(
        unlinkMissing(
          'Випадок: [`spec/cases/a.yaml`](../../../spec/cases/a.yaml); '
          '[Торгівля](../trade.md)',
          (href) => href.endsWith('.md'),
        ),
        'Випадок: `spec/cases/a.yaml`; [Торгівля](../trade.md)',
      );
    });
  });

  group('the pieces of a page', () {
    test('runs end at an empty line before a new paragraph or table', () {
      final md = [
        'а' * 50,
        '',
        '| Дт | Кт |',
        '|---|---|',
        '| 311 | 681 |',
        '',
        '- пункт',
        '',
        '- ще пункт',
        '',
        'б' * 10,
      ].join('\n');
      final runs = splitRuns(md, 40);
      expect(runs, hasLength(3));
      expect(runs[0], 'а' * 50);
      // A table is never cut; the items of a list stay together.
      expect(runs[1], startsWith('| Дт | Кт |'));
      expect(runs[1], contains('- ще пункт'));
      expect(runs[2], 'б' * 10);
    });

    test('a table is a piece of its own, however short the text around it', () {
      final runs = splitRuns(
        [
          'Проводки:',
          '',
          '| Дт | Кт |',
          '|---|---|',
          '| 311 | 681 |',
          '',
          'Кінець.',
        ].join('\n'),
        3000,
      );
      expect(runs, [
        'Проводки:',
        '| Дт | Кт |\n|---|---|\n| 311 | 681 |',
        'Кінець.',
      ]);
      expect(BookItem.text(runs[1]).isTable, isTrue);
      expect(BookItem.text(runs[0]).isTable, isFalse);
    });

    test('nothing is cut inside a fenced block', () {
      final md = ['x' * 50, '```', '', 'код', '', '```', 'кінець'].join('\n');
      expect(splitRuns(md, 10), hasLength(1));
    });
  });

  group('hits of the server', () {
    test('the found words in **…** become the marks', () {
      final s = snippetOfMarked(
        '…правило **TRD-77**: аванс **681**',
        anchor: 'traderule-1',
        heading: '`trade/rule-1`',
      );
      expect(s.text, '…правило TRD-77: аванс 681');
      expect(
        [for (final (a, b) in s.highlights) s.text.substring(a, b)],
        ['TRD-77', '681'],
      );
      expect(s.anchor, 'traderule-1');
    });
  });

  group('the order of parts', () {
    BookPageMeta part(String id, int? n, int? of) => BookPageMeta(
      id: id,
      title: id,
      parent: 'book/x',
      partNumber: n,
      partCount: of,
    );

    test('by `partNumber` of the server, each series of `partCount` apart, '
        'the rest where it came', () {
      final pages = [
        part('vat-1', 1, 3),
        part('vat-3', 3, 3),
        part('vat-2', 2, 3),
        part('scenarios', null, null),
        // Two series of two side by side: not mixed.
        part('hr-2', 2, 2),
        part('hr-1', 1, 2),
        part('leave-1', 1, 2),
        part('leave-2', 2, 2),
      ];
      expect(
        [for (final p in naturalParts(pages)) p.id],
        [
          'vat-1',
          'vat-2',
          'vat-3',
          'scenarios',
          'hr-1',
          'hr-2',
          'leave-1',
          'leave-2',
        ],
      );
    });
  });
}
