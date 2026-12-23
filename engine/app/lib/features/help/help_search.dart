import '../../core/format/search_text.dart';
import 'help_markdown.dart';
import 'help_models.dart';

/// Abbreviations expanded in queries when the server has no
/// `synonyms.yaml`.
const defaultHelpSynonyms = <String, String>{
  'ПН': 'податкова накладна',
  'РК': 'розрахунок коригування',
  'ОСВ': 'оборотно-сальдова відомість',
  'ОЗ': 'основні засоби',
  'НМА': 'нематеріальні активи',
  'ЄСВ': 'єдиний соціальний внесок',
  'ПДФО': 'податок на доходи фізичних осіб',
  'ВЗ': 'військовий збір',
  'ЄП': 'єдиний податок',
  'СЕА': 'система електронного адміністрування',
  'МД': 'митна декларація',
  'ЗП': 'зарплата',
};

/// Text normalization of the help, the same as in the server's search
/// (`help.search`, `engine/crates/server/src/help/search.rs` `tokens`): lower
/// case, apostrophes removed (every way of writing one, [apostrophes]). A word
/// is letters, digits and `_`, so a code of the program (`sales_invoice`) is
/// one word, but a `_` at its ends (Markdown emphasis) is not part of it. A dot
/// between two digits keeps a clause number or a date as one word (`14.1.36`,
/// `01.03.2026`). Words shorter than 2 characters are dropped.
List<String> helpTokens(String text) => [
  for (final m in _token.allMatches(
    text.toLowerCase().replaceAll(apostrophes, ''),
  ))
    if (m[0]!.replaceAll(_edgeUnderscores, '') case final w
        when w.runes.length >= 2)
      w,
];

/// Letters, digits, `_` and a dot between two digits.
final _token = RegExp(
  r'(?:[\p{L}\p{N}_]|(?<=\p{N})\.(?=\p{N}))+',
  unicode: true,
);
final _edgeUnderscores = RegExp(r'^_+|_+$');

/// Page prepared for searching.
class HelpSearchDoc {
  HelpSearchDoc({
    required this.id,
    required this.title,
    required this.order,
    required List<String> keywords,
    required this.blocks,
  }) : titleTokens = helpTokens(title).toSet(),
       keywordTokens = helpTokens(keywords.join(' ')).toSet(),
       headingTokens = {
         for (final b in blocks)
           if (b.heading != null && b.heading!.level >= 2)
             ...helpTokens(b.heading!.text),
       },
       bodyTokens = [for (final b in blocks) ...helpTokens(b.text)];

  /// Built from a parsed page; the body is the plain text of every block.
  factory HelpSearchDoc.of(HelpDocument doc) => HelpSearchDoc(
    id: doc.meta.id,
    title: doc.meta.title,
    order: doc.meta.order,
    keywords: doc.meta.keywords,
    blocks: [
      for (final b in doc.blocks)
        (heading: b.heading, text: markdownToPlain(b.body)),
    ],
  );

  final String id;
  final String title;
  final int order;
  final List<({HelpHeading? heading, String text})> blocks;
  final Set<String> titleTokens;
  final Set<String> keywordTokens;
  final Set<String> headingTokens;
  final List<String> bodyTokens;

  /// Weight of the best occurrence of [token] (prefix match): 10 in the title,
  /// 6 in keywords, 4 in a `##`/`###` heading, 1 in body text.
  int score(String token) {
    bool any(Iterable<String> words) => words.any((w) => w.startsWith(token));
    if (any(titleTokens)) return 10;
    if (any(keywordTokens)) return 6;
    if (any(headingTokens)) return 4;
    if (any(bodyTokens)) return 1;
    return 0;
  }
}

/// Fragment of a search result with the matched ranges to highlight.
class HelpSnippet {
  const HelpSnippet({
    required this.text,
    required this.highlights,
    this.anchor,
    this.heading,
  });

  final String text;

  /// `(start, end)` ranges inside [text].
  final List<(int, int)> highlights;

  /// Anchor of the nearest heading above the fragment.
  final String? anchor;
  final String? heading;
}

class HelpHit {
  const HelpHit({
    required this.id,
    required this.title,
    required this.score,
    required this.snippets,
    this.part = HelpPart.features,
  });

  final String id;
  final String title;
  final int score;
  final List<HelpSnippet> snippets;

  /// Where the page is: «Можливості програми» or the book.
  final HelpPart part;
}

/// The links within [synonyms] (key tokens → expansion tokens): a key whose
/// expansion is a single token that is itself a key leads to that key («цпх» →
/// «цпд»), mirroring `link` on the server
/// (`engine/crates/server/src/help/search.rs`). Only one step is allowed: a
/// chain of three keys, a cycle or a key that expands into itself makes the
/// file invalid. The result is then `null`, and the search works without chains
/// (the server logs a warning and does the same).
Map<String, String>? linkHelpSynonyms(Map<String, List<String>> synonyms) {
  String? nextOf(List<String> expansion) =>
      expansion.length == 1 && synonyms.containsKey(expansion.single)
      ? expansion.single
      : null;
  final links = <String, String>{};
  for (final MapEntry(:key, :value) in synonyms.entries) {
    final next = nextOf(value);
    if (next == null) continue;
    if (next == key) return null;
    if (nextOf(synonyms[next]!) != null) return null;
    links[key] = next;
  }
  return links;
}

/// Deterministic client-side search over all pages: every query token, or its
/// whole synonym phrase, must occur (AND). A page's score is the sum of the
/// best weights of the tokens, and ties are broken by the page `order`.
class HelpSearch {
  HelpSearch(this.docs, {Map<String, String> synonyms = defaultHelpSynonyms})
    : _synonyms = {
        for (final e in synonyms.entries)
          if (helpTokens(e.key).isNotEmpty)
            helpTokens(e.key).join(' '): helpTokens(e.value),
      } {
    _then = linkHelpSynonyms(_synonyms) ?? const {};
  }

  final List<HelpSearchDoc> docs;
  final Map<String, List<String>> _synonyms;

  /// The key a former abbreviation leads to ([linkHelpSynonyms]).
  late final Map<String, String> _then;

  /// The alternatives for each query token: the token itself and, for an
  /// abbreviation, the tokens of its expansion. For a former abbreviation
  /// («ЦПХ: ЦПД»), also the expansion tokens of the abbreviation it leads to
  /// («ЦПД: цивільно-правовий договір»), one step, as the server does.
  List<List<List<String>>> _groups(String query) => [
    for (final t in helpTokens(query))
      [
        [t],
        if (_synonyms[t] case final syn? when syn.isNotEmpty) syn,
        if (_synonyms[_then[t]] case final next? when next.isNotEmpty) next,
      ],
  ];

  List<HelpHit> search(String query, {int snippetCount = 3}) {
    final groups = _groups(query);
    if (groups.isEmpty) return const [];
    final hits = <(HelpHit, int)>[];
    for (final doc in docs) {
      var total = 0;
      var matched = true;
      final used = <String>{};
      for (final alternatives in groups) {
        var best = 0;
        List<String>? bestTokens;
        for (final tokens in alternatives) {
          var sum = 0;
          var all = true;
          for (final t in tokens) {
            final s = doc.score(t);
            if (s == 0) {
              all = false;
              break;
            }
            sum += s;
          }
          if (all && sum > best) {
            best = sum;
            bestTokens = tokens;
          }
        }
        if (bestTokens == null) {
          matched = false;
          break;
        }
        total += best;
        used.addAll(bestTokens);
      }
      if (!matched) continue;
      hits.add((
        HelpHit(
          id: doc.id,
          title: doc.title,
          score: total,
          snippets: _snippets(doc, used, snippetCount),
        ),
        doc.order,
      ));
    }
    hits.sort((a, b) {
      final c = b.$1.score.compareTo(a.$1.score);
      return c != 0 ? c : a.$2.compareTo(b.$2);
    });
    return [for (final h in hits) h.$1];
  }

  /// A word of a fragment as [helpTokens] sees it (codes with `_`,
  /// numbers with dots), apostrophes inside it included.
  static final _word = RegExp(
    r'[\p{L}\p{N}_ʼ’'
    "'"
    r'`]+(?:\.\p{N}+)*',
    unicode: true,
  );
  static const _length = 160;

  List<HelpSnippet> _snippets(
    HelpSearchDoc doc,
    Set<String> tokens,
    int count,
  ) {
    final out = <HelpSnippet>[];
    bool matches(String word) {
      final n = helpTokens(word);
      return n.isNotEmpty && tokens.any((t) => n.first.startsWith(t));
    }

    for (final block in doc.blocks) {
      final text = block.text.replaceAll('\n', ' ');
      var from = 0;
      for (final m in _word.allMatches(text)) {
        if (out.length >= count) return out;
        if (m.start < from || !matches(m[0]!)) continue;
        var start = (m.start - 40).clamp(0, text.length);
        if (start > 0) {
          final space = text.lastIndexOf(' ', start);
          start = space < 0 ? 0 : space + 1;
        }
        var end = (start + _length).clamp(0, text.length);
        if (end < text.length) {
          final space = text.lastIndexOf(' ', end);
          if (space > m.end) end = space;
        }
        final fragment = text.substring(start, end);
        final highlights = <(int, int)>[
          for (final w in _word.allMatches(fragment))
            if (matches(w[0]!)) (w.start, w.end),
        ];
        final prefix = start > 0 ? '…' : '';
        final suffix = end < text.length ? '…' : '';
        out.add(
          HelpSnippet(
            text: '$prefix$fragment$suffix',
            highlights: [
              for (final (a, b) in highlights)
                (a + prefix.length, b + prefix.length),
            ],
            anchor: block.heading?.anchor,
            heading: block.heading?.text,
          ),
        );
        from = end;
      }
    }
    return out;
  }
}
