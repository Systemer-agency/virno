import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/help/help_book.dart';
import 'package:oblik/features/help/help_markdown.dart';

import 'fake_rpc.dart';

/// A page of [FakeBook]: its Markdown as `help.page.get` returns it (without
/// the generator's mark), its title and its parent.
typedef FakeBookPage = ({String title, String? parent, String markdown});

/// The book of accounting rules, served as `ledgerd` serves it:
/// `help.page.list {part: BOOK}`; `help.page.get {id, from?}`, which returns
/// the text in parts of [partLines] whole lines with `next` and the headings of
/// the whole page with the server's anchors; and
/// `help.search {query, part: BOOK}` with the hits of [found] (by query), each
/// excerpt marking the found words `**…**`.
class FakeBook {
  FakeBook(
    this.pages, {
    this.partLines = 10000,
    Map<String, List<JsonMap>> found = const {},
  }) : found = {...found};

  final Map<String, FakeBookPage> pages;
  final int partLines;
  final Map<String, List<JsonMap>> found;

  /// The `from` of every `help.page.get`, by page.
  final requestedParts = <String, List<int>>{};

  void install(FakeRpc rpc) => rpc
    ..onValue('help.page.list', {
      'pages': [
        for (final e in pages.entries)
          {
            'id': e.key,
            'part': 'BOOK',
            'title': e.value.title,
            'parent': ?e.value.parent,
          },
      ],
    })
    ..on('help.page.get', (p) {
      final id = p['id'].toString();
      final page = pages[id];
      if (page == null) {
        throw RpcException(
          code: RpcErrorCode.notFound,
          message: 'Сторінку довідки «$id» не знайдено',
        );
      }
      final from = (p['from'] as num?)?.toInt() ?? 0;
      (requestedParts[id] ??= []).add(from);
      final lines = page.markdown.split('\n');
      final end = (from + partLines).clamp(0, lines.length);
      return {
        'id': id,
        'part': 'BOOK',
        'title': page.title,
        'parent': ?page.parent,
        'markdown': '${lines.sublist(from, end).join('\n')}\n',
        'headings': [
          for (final b in splitBlocks(page.markdown))
            if (b.heading case final h?)
              {
                'level': h.level,
                'text': h.text,
                'anchor': bookAnchorOf(h.text),
              },
        ],
        'size': page.markdown.length,
        'from': from,
        if (end < lines.length) 'next': end,
      };
    })
    ..on('help.search', (p) {
      final query = p['query'].toString();
      final hits = found[query] ?? const <JsonMap>[];
      return {
        'words': [query.toLowerCase()],
        'synonyms': <JsonMap>[],
        'total': hits.length,
        'hits': hits,
      };
    });
}

/// A hit of `help.search` on the page [id] of the book.
JsonMap bookHit(
  String id,
  String title, {
  required int score,
  required String excerpt,
  String? heading,
  String? anchor,
}) => {
  'id': id,
  'part': 'BOOK',
  'title': title,
  'score': score,
  'excerpts': [
    {'heading': ?heading, 'anchor': ?anchor, 'text': excerpt},
  ],
};

/// A small book: its first page and the areas «Торгівля» (with one part of
/// rules) and «ПДВ». The part has a table of entries, a norm with its address,
/// an accounting scenario and links to the area and to a rule of the part.
FakeBook sampleBook({int partLines = 10000, int rules = 2}) => FakeBook({
  bookRootId: (
    title: 'Книга облікових правил',
    parent: null,
    markdown:
        '# Книга облікових правил\n\n'
        'Як програма веде облік.\n\n'
        '## Ділянки\n\n'
        '| Ділянка | Правил |\n|---|---|\n'
        '| [Торгівля і розрахунки з контрагентами](trade.md) | $rules |\n'
        '| [Податок на додану вартість](vat.md) | 1 |\n',
  ),
  'book/trade': (
    title: 'Торгівля і розрахунки з контрагентами',
    parent: bookRootId,
    markdown:
        '# Торгівля і розрахунки з контрагентами\n\n'
        'Закупівля й реалізація.\n\n'
        '## Правила\n\n'
        '- [Торгівля, частина 1 з 1](trade/trade-1.md) — $rules правил\n\n'
        '| Правило | Назва |\n|---|---|\n'
        '| [`trade/rule-2`](trade/trade-1.md#traderule-2) | Друге правило |\n',
  ),
  'book/trade/trade-1': (
    title: 'Торгівля і розрахунки з контрагентами — Торгівля, частина 1 з 1',
    parent: 'book/trade',
    markdown: tradeRules(rules),
  ),
  'book/vat': (
    title: 'Податок на додану вартість',
    parent: bookRootId,
    markdown:
        '# Податок на додану вартість\n\n'
        'Податкові накладні, ЄРПН. Повернутися до '
        '[ділянок](README.md#ділянки).\n',
  ),
}, partLines: partLines);

/// The rules part of «Торгівля»: [count] rules `trade/rule-N`, each with its
/// entries; the first has the norm, the accounting scenario and the links.
String tradeRules(int count) {
  final b = StringBuffer(
    '# Торгівля і розрахунки з контрагентами — Торгівля, частина 1 з 1\n\n',
  );
  for (var n = 1; n <= count; n++) {
    b
      ..writeln('## `trade/rule-$n`')
      ..writeln()
      ..writeln('**Правило $n: аванс покупця 1 200,00**')
      ..writeln()
      ..writeln('Норми:')
      ..writeln('- ПКУ п. 187.1 — https://zakon.rada.gov.ua/laws/show/2755-17')
      ..writeln()
      ..writeln(
        'Випадок: [spec/cases/trade/rule-$n.yaml]'
        '(../../../spec/cases/trade/rule-$n.yaml)',
      )
      ..writeln()
      ..writeln('*Проводки (серед інших):*')
      ..writeln()
      ..writeln('| Дт | Субконто Дт | Кт | Субконто Кт | Сума |')
      ..writeln('|---|---|---|---|---|')
      ..writeln(
        '| 311 | Поточний рахунок | 681 | ТОВ «Покупець», Договір продажу '
        '№$n | 1 200,$n |',
      )
      ..writeln()
      ..writeln(
        'Ділянка — [Торгівля](../trade.md); наступне — '
        '[правило ${n + 1}](#traderule-${n + 1}).',
      )
      ..writeln();
  }
  return b.toString();
}
