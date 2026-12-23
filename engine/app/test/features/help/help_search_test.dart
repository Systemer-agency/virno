import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/help/help_markdown.dart';
import 'package:oblik/features/help/help_search.dart';

/// Corpus of the help (simplified pages A, B, C).
const pageA = '''---
id: sales
title: Продаж
order: 30
keywords: [реалізація, накладна, аванс]
---

### Реалізація товарів і послуг

Документ створює податкова накладна за першою подією. Окремо формується
податкова накладна на аванс.
''';

const pageB = '''---
id: vat
title: ПДВ
order: 120
keywords: [податкова накладна, ЄРПН, СЕА]
---

### Податкова накладна

Накладна складається на дату першої події. Накладна реєструється в ЄРПН.

### Розрахунок коригування

Коригує накладна, накладна, накладна, накладна, накладна.
''';

const pageC = '''---
id: closing
title: Закриття періоду
order: 140
keywords: [закриття, 79]
---

## Кроки

Крок контролю звіряє суми податкових накладних з деклараціями.
''';

HelpSearch corpus() => HelpSearch([
  for (final (id, md) in [('sales', pageA), ('vat', pageB), ('closing', pageC)])
    HelpSearchDoc.of(parseHelpDocument(id, md)),
]);

void main() {
  group('П6 golden', () {
    test(
      '«ПН» → synonym «податкова накладна»: [B (12), A (7)], C excluded',
      () {
        final hits = corpus().search('ПН');
        expect(
          [for (final h in hits) (h.id, h.score)],
          [('vat', 12), ('sales', 7)],
        );
      },
    );

    test('«накладн» → [A, B, C]: the A/B tie is broken by order', () {
      final hits = corpus().search('накладн');
      expect(
        [for (final h in hits) (h.id, h.score)],
        [('sales', 6), ('vat', 6), ('closing', 1)],
      );
    });
  });

  group('normalisation', () {
    test('lower case, apostrophes removed, short tokens dropped', () {
      expect(helpTokens('Обов’язкові платежі, 643 і ПДВ'), [
        'обовязкові',
        'платежі',
        '643',
        'пдв',
      ]);
      expect(helpTokens('м\'ясо'), ['мясо']);
    });

    test('a code with `_` and a number with dots are one word, as on the '
        'server (help.search)', () {
      expect(
        helpTokens(
          'trade.sales_invoice, п. 198.5 ПКУ від 01.03.2026, _курсив_, кінець.',
        ),
        [
          'trade',
          'sales_invoice',
          '198.5',
          'пку',
          'від',
          '01.03.2026',
          'курсив',
          'кінець',
        ],
      );
      expect(helpTokens('TRD-77, рахунок 281, пп. 14.1.36'), [
        'trd',
        '77',
        'рахунок',
        '281',
        'пп',
        '14.1.36',
      ]);
    });

    test('a query with a code or a clause finds the page that has it', () {
      final s = HelpSearch([
        HelpSearchDoc.of(
          parseHelpDocument(
            'sales',
            '## Документ\n\nКод `trade.sales_invoice`, пп. 14.1.36 ПКУ.\n',
          ),
        ),
        HelpSearchDoc.of(
          parseHelpDocument(
            'retail',
            '## Інше\n\nПродаж (sales), рахунок (invoice), п. 14.1.\n',
          ),
        ),
      ]);
      expect(s.search('sales_invoice').map((h) => h.id), ['sales']);
      expect(s.search('14.1.36').map((h) => h.id), ['sales']);
      expect(s.search('14.1.37'), isEmpty);
      final snippet = s.search('sales_invoice').single.snippets.first;
      final (a, b) = snippet.highlights.single;
      expect(snippet.text.substring(a, b), 'sales_invoice');
    });

    test('every token must match (AND); accounts are ordinary tokens', () {
      final s = corpus();
      expect(s.search('накладн ЄРПН').map((h) => h.id), ['vat']);
      expect(s.search('79').map((h) => h.id), ['closing']);
      expect(s.search('амортизація'), isEmpty);
      expect(s.search('  '), isEmpty);
    });

    test('server synonyms replace the built-in ones', () {
      final s = HelpSearch(
        [HelpSearchDoc.of(parseHelpDocument('closing', pageC))],
        synonyms: {'ЗК': 'закриття'},
      );
      expect(s.search('ЗК').single.id, 'closing');
      expect(s.search('ПН'), isEmpty);
    });
  });

  group('a former abbreviation (one step of a chain, as the server)', () {
    // Three sections: one names only the current abbreviation, one only the
    // full name, one only the former abbreviation.
    HelpSearchDoc page(String id, String text) => HelpSearchDoc.of(
      parseHelpDocument(
        id,
        '---\nid: $id\ntitle: Розділ $id\norder: 1\n---\n\n$text\n',
      ),
    );
    final docs = [
      page('current', 'Акт за ЦПД нараховує податки.'),
      page('full', 'Гіг-контракт — цивільно-правовий договір.'),
      page('former', 'Рахунок ЦПХ у старій програмі.'),
    ];
    const chain = {'ЦПХ': 'ЦПД', 'ЦПД': 'цивільно-правовий договір'};

    test('«ЦПХ» finds «ЦПД» and the full name of «ЦПД»', () {
      final s = HelpSearch(docs, synonyms: chain);
      expect(s.search('ЦПХ').map((h) => h.id).toSet(), {
        'current',
        'full',
        'former',
      });
    });

    test('«ЦПД» behaves as before: itself and its expansion only', () {
      final s = HelpSearch(docs, synonyms: chain);
      expect(s.search('ЦПД').map((h) => h.id).toSet(), {'current', 'full'});
    });

    test('a chain of three keys, a cycle or a key into itself: no chains, '
        'the search does not fail', () {
      for (final bad in [
        {'АА': 'ББ', 'ББ': 'ВВ', 'ВВ': 'цивільно-правовий договір'},
        {'АА': 'ББ', 'ББ': 'АА'},
        {'АА': 'АА'},
      ]) {
        final tokens = {
          for (final e in bad.entries)
            helpTokens(e.key).join(' '): helpTokens(e.value),
        };
        expect(linkHelpSynonyms(tokens), isNull, reason: '$bad');
        final s = HelpSearch(docs, synonyms: {...chain, ...bad});
        // With the chains of the whole file off, «ЦПХ» is one step again.
        expect(s.search('ЦПХ').map((h) => h.id).toSet(), {'current', 'former'});
      }
    });
  });

  group('snippets', () {
    test('up to 3 fragments with highlights and the nearest anchor', () {
      final hit = corpus().search('накладн').firstWhere((h) => h.id == 'vat');
      expect(hit.snippets.length, lessThanOrEqualTo(3));
      final first = hit.snippets.first;
      expect(first.anchor, 'податкова-накладна');
      expect(first.highlights, isNotEmpty);
      final (a, b) = first.highlights.first;
      expect(first.text.substring(a, b).toLowerCase(), startsWith('накладн'));
    });
  });
}
