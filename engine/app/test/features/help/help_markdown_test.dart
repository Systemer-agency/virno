import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/features/help/help_markdown.dart';
import 'package:oblik/features/help/help_models.dart';
import 'package:oblik/features/help/help_page/help_page.dart';

const page = '''---
id: sales
title: Продаж
section: sales
order: 30
status: partial
modules: [trade, vat]
orgKinds: [legal, fop]
keywords: [реалізація, 361]
---

Вступ до сторінки.

## Документи

### Реалізація товарів і послуг {#doc-trade.sales_invoice}

Текст <!-- службова примітка --> про реалізацію.

```text
## не заголовок
```

### Реалізація товарів і послуг

<!-- auto:documents -->
''';

void main() {
  test('whom a page concerns: the front matter names the kinds of an '
      'organization as `legal` and `fop`', () {
    final both = parseHelpDocument('sales', page).meta;
    expect(both.concerns(OrgKind.legal), isTrue);
    expect(both.concerns(OrgKind.fop), isTrue);
    final legal = parseHelpDocument(
      'assets',
      page.replaceFirst('[legal, fop]', '[legal]'),
    ).meta;
    expect(legal.concerns(OrgKind.legal), isTrue);
    expect(legal.concerns(OrgKind.fop), isFalse);
    final everyone = parseHelpDocument(
      'platform',
      page.replaceFirst('orgKinds: [legal, fop]\n', ''),
    ).meta;
    expect(everyone.concerns(OrgKind.fop), isTrue);
  });

  test('front matter, blocks and anchors', () {
    final doc = parseHelpDocument('sales', page);
    expect(doc.meta.title, 'Продаж');
    expect(doc.meta.section, 'sales');
    expect(doc.meta.status, PageStatus.partial);
    expect(doc.meta.modules, ['trade', 'vat']);
    expect(doc.meta.keywords, ['реалізація', '361']);
    expect(doc.blocks.first.heading, isNull);
    expect(doc.blocks.first.body, 'Вступ до сторінки.');
    expect(
      [for (final h in doc.headings) h.anchor],
      ['документи', 'doc-trade.sales_invoice', 'реалізація-товарів-і-послуг'],
    );
    final invoice = doc.blocks[2];
    expect(invoice.heading!.text, 'Реалізація товарів і послуг');
    expect(invoice.body, isNot(contains('службова')));
    // A heading inside a code fence is text.
    expect(invoice.body, contains('## не заголовок'));
    expect(doc.blocks.last.body, '<!-- auto:documents -->');
  });

  test('index metadata fills a page without front matter', () {
    final doc = parseHelpDocument(
      'vat',
      '## ПДВ\n\nТекст',
      indexMeta: const HelpPageMeta(id: 'vat', title: 'ПДВ', order: 120),
    );
    expect(doc.meta.title, 'ПДВ');
    expect(doc.meta.order, 120);
  });

  test('duplicate headings get unique anchors', () {
    final blocks = splitBlocks('## Звіти\n\n## Звіти\n');
    expect([for (final b in blocks) b.heading!.anchor], ['звіти', 'звіти-2']);
  });

  test('automatic appendix tables from metadata', () {
    final out = expandAutoMarkers(
      'До\n<!-- auto:documents -->\nПісля',
      rows: (kind) => kind == 'documents'
          ? [
              (
                code: 'trade.sales_invoice',
                label: 'Реалізація | послуг',
                note: 'проводиться',
              ),
            ]
          : const [],
    );
    expect(out, contains('| Документ | Проведення |'));
    expect(out, contains('| Реалізація / послуг | проводиться |'));
    expect(out, isNot(contains('trade.sales_invoice')));
    final withCodes = expandAutoMarkers(
      '<!-- auto:reports -->',
      rows: (_) => [(code: 'trial_balance', label: 'ОСВ', note: 'Звітність')],
      showCodes: true,
    );
    expect(withCodes, contains('`trial_balance`'));
    expect(
      expandAutoMarkers('<!-- auto:printForms -->', rows: (_) => const []),
      contains('немає даних'),
    );
  });

  test('plain text for search drops markup', () {
    expect(
      markdownToPlain('| Дт | Кт |\n|---|---|\n| **361** | [702](app:x) |'),
      'Дт Кт\n361 702',
    );
  });

  test('synonyms and index parsing', () {
    expect(parseSynonyms('ПН: податкова накладна\nЗП: [заробітна, плата]'), {
      'ПН': 'податкова накладна',
      'ЗП': 'заробітна плата',
    });
    final index = parseHelpIndex({
      'pages': [
        {'id': 'b', 'title': 'B', 'order': 20},
        {'id': 'a', 'title': 'A', 'order': 10},
      ],
    });
    expect([for (final p in index) p.id], ['a', 'b']);
  });

  group('links of the pages', () {
    test('app: deep links', () {
      expect(
        (helpLinkTarget(
          'app:/documents/new/trade.sales_invoice',
        ) as HelpLinkApp).location,
        '/documents/new/trade.sales_invoice',
      );
      expect(
        (helpLinkTarget('app:report/trial_balance') as HelpLinkApp).location,
        '/reports/trial_balance',
      );
      expect(
        (helpLinkTarget('app:section/inventory') as HelpLinkApp).location,
        '/section/inventory',
      );
    });

    test('anchors, other pages and external norms', () {
      expect(
        (helpLinkTarget('#doc-vat.tax_invoice') as HelpLinkAnchor).anchor,
        'doc-vat.tax_invoice',
      );
      final page =
          helpLinkTarget('03-sales.md#doc-trade.sales_invoice') as HelpLinkPage;
      expect((page.id, page.anchor), ('sales', 'doc-trade.sales_invoice'));
      expect(
        helpLinkTarget('https://zakon.rada.gov.ua/laws/show/996-14'),
        isA<HelpLinkExternal>(),
      );
    });
  });

  test('tableRuns: each table a run of its own, the text between them one '
      'run; a «|» in a fenced block is text', () {
    const md =
        'Вступ.\n\n| Що | Де |\n|---|---|\n| ПН | ПДВ |\n\nПісля.\n'
        'Ще рядок.\n\n```\n| не таблиця |\n```\n\n| A |\n|---|\n| 1 |';
    final runs = tableRuns(md);
    expect([for (final r in runs) r.table], [false, true, false, true]);
    expect(runs[1].markdown, '| Що | Де |\n|---|---|\n| ПН | ПДВ |');
    expect(runs[2].markdown, 'Після.\nЩе рядок.\n\n```\n| не таблиця |\n```');
    expect(markdownToCopyText(runs[1].markdown), 'Що\tДе\nПН\tПДВ');
    expect(tableRuns('Лише текст.'), [(markdown: 'Лише текст.', table: false)]);
    expect(tableRuns(''), isEmpty);
  });
}
