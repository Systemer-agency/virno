/// How the client compares typed text with names when it searches on its own
/// (Ctrl+K, the lists of reports and catalogs, the chart of accounts, the
/// type-ahead of a list): one rule for every search.
///
/// Both case and the way the apostrophe is written are ignored. Ukrainian text
/// writes it as `ʼ` (U+02BC, the orthographic apostrophe of the spelling rules
/// and of a Ukrainian keyboard layout), `’` (U+2019, from the autocorrect of a
/// word processor or phone) or the typewriter `'` (U+0027, as in the
/// classifiers: «Комп'ютерне програмування» of КВЕД). An accountant does not
/// see the difference and should not need to know about it: «Компʼютерне»,
/// «Комп’ютерне» and «Комп'ютерне» find the same.
///
/// The server searches (`catalog.list {search}`, `doc.list`, `meta.accounts`,
/// `api.search`) apply the same rule on the server.
library;

/// Every character that stands for the apostrophe in Ukrainian text: `'`
/// (U+0027), `ʼ` (U+02BC), `’` (U+2019), `‘` (U+2018), `` ` `` (U+0060),
/// `´` (U+00B4), `ʹ` (U+02B9), `′` (U+2032).
final RegExp apostrophes = RegExp("['ʼ’‘`´ʹ′]");

/// Folds [text] the way the client's searches compare it: lower case, with
/// every apostrophe written as `'` (U+0027).
String searchFold(String text) =>
    text.toLowerCase().replaceAll(apostrophes, "'");

/// Whether [text] contains [query] after [searchFold]; an empty (or blank)
/// query matches any text.
bool searchContains(String text, String query) {
  final q = searchFold(query.trim());
  return q.isEmpty || searchFold(text).contains(q);
}

/// Whether [text] starts with [query] by [searchFold].
bool searchStartsWith(String text, String query) =>
    searchFold(text).startsWith(searchFold(query));

// --- How well a name answers a query ------------------------------

/// How well a name matches a typed query ([searchMatch]), best first. A list
/// sorted by it puts what was meant above what merely resembles it: «облікова
/// політика» ⏎ opens «Облікова політика», not a wizard whose hint mentions the
/// policy, and a loose match never ranks above an exact one.
enum SearchRank {
  /// The name is the query.
  exact,

  /// The name starts with the query.
  prefix,

  /// Every word of the query is part of the name («звіт дос» finds «Звіт служби
  /// доставки») or another form of one of its words («податкові статуси» finds
  /// «Податковий статус», [searchSameWord]).
  words,

  /// Every word of the query is a word (or another form of a word) of the
  /// item's other texts: its keywords, another full name or its kind. These are
  /// words the accountant searches with («премія» finds «Заохочення», which has
  /// the keyword «премія»). This rank is above the loose matches of the name,
  /// so that a typed word never ranks below letters that merely appear in order
  /// (those of «премія» also do in «Переміщення товарів»).
  keywords,

  /// The query, without its spaces, splits into the beginnings of words of the
  /// name, in order; words in between may be skipped («звітдос» finds «**Звіт**
  /// служби **дос**тавки», «осв» finds «**О**боротно-**с**альдова
  /// **в**ідомість»).
  wordStarts,

  /// The query's letters appear in the name in order, the first at the start of
  /// a word: the loosest match («склд» finds «Склад», «авнсзв» finds «Авансовий
  /// звіт»). Only for queries of at least [searchLettersMin] letters, since
  /// shorter ones match nearly every name.
  letters,

  /// Every word of the query is found in the name and the other texts of the
  /// item together (a category, keywords, a synonym), not in the name alone.
  other,
}

/// The least number of letters a query needs for [SearchRank.letters].
const searchLettersMin = 3;

/// How [searchMatch] found a query in a name.
class SearchMatch implements Comparable<SearchMatch> {
  const SearchMatch(this.rank, this.ranges, {this.spread = 0});

  final SearchRank rank;

  /// `(start, end)` of the found parts in the name as it is written (not
  /// folded), sorted, not overlapping: what a list highlights
  /// (`MatchText` of the design system). Empty for [SearchRank.other].
  final List<(int, int)> ranges;

  /// How loose the match is within its [rank] (only for the loose ranks; 0 for
  /// the others): the number of unused words of the name for
  /// [SearchRank.wordStarts], the number of letters between the found ones for
  /// [SearchRank.letters]. Lower is better: «пн» is closer to «Податкова
  /// накладна» than to «Поліпшення необоротних активів».
  final int spread;

  /// The better match first: by [rank], then by [spread].
  @override
  int compareTo(SearchMatch other) {
    final byRank = rank.index.compareTo(other.rank.index);
    return byRank != 0 ? byRank : spread.compareTo(other.spread);
  }

  @override
  bool operator ==(Object other) =>
      other is SearchMatch &&
      other.rank == rank &&
      other.spread == spread &&
      _sameRanges(other.ranges, ranges);

  @override
  int get hashCode => Object.hash(rank, spread, Object.hashAll(ranges));

  @override
  String toString() => 'SearchMatch(${rank.name}, $ranges, spread: $spread)';
}

bool _sameRanges(List<(int, int)> a, List<(int, int)> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// How [name] matches [query] under the single rule for every name search in
/// the client ([searchFold]: case and the way the apostrophe is written do not
/// matter): `null` if it does not match, otherwise the [SearchRank] and the
/// matched parts of the name to highlight.
///
/// [also] holds the other texts of the item (its category, keywords, the
/// expansion of an abbreviation): every word of the query found in the name and
/// in them together gives [SearchRank.other].
///
/// [aliases] holds the other full names of the item: its abbreviation («ПН» of
/// «Податкова накладна»), the prefix of its numbers («ПКО»). A query equal to
/// one of them counts as much as the name ([SearchRank.exact], with nothing to
/// highlight in the name): «пн» ⏎ takes «Податкова накладна», not «Помічник
/// налаштування», whose words merely start with «п» and «н» (in «Створити», the
/// abbreviation comes before the initials). A part of an alias is searched like
/// [also].
///
/// With `fuzzy: false` only [SearchRank.exact], [SearchRank.prefix],
/// [SearchRank.words], [SearchRank.keywords] and [SearchRank.other] are tried,
/// to highlight what a server search found by parts of words (the list under a
/// reference field).
///
/// A blank query matches every name: [SearchRank.words] without ranges.
SearchMatch? searchMatch(
  String name,
  String query, {
  Iterable<String> also = const [],
  Iterable<String> aliases = const [],
  bool fuzzy = true,
}) {
  final q = searchFold(query).trim().split(_spaces).join(' ');
  if (q.isEmpty) return const SearchMatch(SearchRank.words, []);
  final (folded, at) = _foldMapped(name);
  final exactAlias = aliases.any((a) => searchFold(a).trim() == q);
  List<(int, int)> back(Iterable<(int, int)> ranges) => [
    for (final (a, b) in _merged(ranges)) (at[a], at[b]),
  ];

  if (folded == q) return SearchMatch(SearchRank.exact, back([(0, q.length)]));
  if (exactAlias) return const SearchMatch(SearchRank.exact, []);
  if (folded.startsWith(q)) {
    return SearchMatch(SearchRank.prefix, back([(0, q.length)]));
  }
  final words = q.split(' ');
  if (words.every(folded.contains)) {
    return SearchMatch(SearchRank.words, back(_wordRanges(folded, words)));
  }
  final spans = _wordStarts(folded);
  if (_formRanges(folded, spans, words) case final ranges?) {
    return SearchMatch(SearchRank.words, back(ranges));
  }
  final others = [
    for (final t in [...also, ...aliases]) searchFold(t),
  ].join(' ');
  if (others.isNotEmpty) {
    final otherWords = [for (final m in _word.allMatches(others)) m.group(0)!];
    if (words.every((w) => otherWords.any((o) => searchSameWord(w, o)))) {
      return const SearchMatch(SearchRank.keywords, []);
    }
  }
  final letters = q.replaceAll(' ', '');
  // Both loose ranks need the letters in the name in their order: a cheap
  // test that turns most names of a long list away before their words are
  // split.
  if (fuzzy && _inOrder(folded, letters)) {
    if (_byWordStarts(folded, letters, spans) case (
      final ranges,
      final spread,
    )) {
      return SearchMatch(SearchRank.wordStarts, back(ranges), spread: spread);
    }
    if (letters.length >= searchLettersMin) {
      if (_byLetters(folded, letters, spans) case (
        final ranges,
        final spread,
      )) {
        return SearchMatch(SearchRank.letters, back(ranges), spread: spread);
      }
    }
  }
  final everything = '$folded $others';
  if (words.every(everything.contains)) {
    return const SearchMatch(SearchRank.other, []);
  }
  return null;
}

/// Whether the typed word [q] is the word [w] of a name or another form of it,
/// both folded ([searchFold]): the same word, its beginning (at least three
/// letters), or a word of about the same length (two letters more or fewer)
/// that differs only in its last two letters: «премії» and «премія»,
/// «податкові» and «податковий», «статуси» and «статус»; «звітдос» is not
/// «звіти». This is stricter than the server search (`word_match` of
/// `openrpc/words.rs`), because the client compares with every name of a list
/// as the user types.
bool searchSameWord(String q, String w) {
  if (q == w) return true;
  if (q.length >= 3 && w.startsWith(q)) return true;
  if (q.length < 4 || w.length < 4 || (q.length - w.length).abs() > 2) {
    return false;
  }
  final longer = q.length < w.length ? w.length : q.length;
  final need = longer - 2 > 4 ? longer - 2 : 4;
  return _commonStart(q, w) >= need ||
      _commonStart(_alternate(q), _alternate(w)) >= need;
}

/// How many first characters [a] and [b] share.
int _commonStart(String a, String b) {
  final n = a.length < b.length ? a.length : b.length;
  var i = 0;
  while (i < n && a[i] == b[i]) {
    i++;
  }
  return i;
}

/// The Ukrainian vowels (folded), for [_alternate].
const _vowels = 'аеєиіїоуюя';

/// «собівартість» → «собівартость»: rewrites the і of the last syllable, before
/// its closing consonants, as о (the closed-syllable alternation), so that
/// «собівартість» matches «собівартості» (the server's `alternate` rule,
/// `openrpc/words.rs`).
String _alternate(String w) {
  var i = w.length - 1;
  while (i >= 0 && !_vowels.contains(w[i])) {
    i--;
  }
  if (i <= 0 || i + 1 >= w.length || w[i] != 'і') return w;
  return '${w.substring(0, i)}о${w.substring(i + 1)}';
}

/// For each of [words], the word of the name in [folded] that matches it by
/// [searchSameWord], highlighted whole; `null` if a word of the query matches
/// none.
List<(int, int)>? _formRanges(
  String folded,
  List<(int, int)> spans,
  List<String> words,
) {
  final out = <(int, int)>[];
  for (final w in words) {
    if (w.isEmpty) continue;
    final at = spans
        .where((s) => searchSameWord(w, folded.substring(s.$1, s.$2)))
        .firstOrNull;
    if (at == null) return null;
    out.add(at);
  }
  return out.isEmpty ? null : out;
}

/// The [items] that match [query] ([searchMatch]) by name ([nameOf]), other
/// texts ([alsoOf]) or full names ([aliasesOf]), best first; equal matches keep
/// their order in [items]. A blank query keeps every item in its order.
List<T> searchRanked<T>(
  Iterable<T> items,
  String query,
  String Function(T item) nameOf, {
  Iterable<String> Function(T item)? alsoOf,
  Iterable<String> Function(T item)? aliasesOf,
  bool fuzzy = true,
}) {
  final found = <(int, SearchMatch, T)>[
    for (final (i, item) in items.indexed)
      if (searchMatch(
            nameOf(item),
            query,
            also: alsoOf?.call(item) ?? const [],
            aliases: aliasesOf?.call(item) ?? const [],
            fuzzy: fuzzy,
          )
          case final m?)
        (i, m, item),
  ];
  found.sort((a, b) {
    final byMatch = a.$2.compareTo(b.$2);
    return byMatch != 0 ? byMatch : a.$1.compareTo(b.$1);
  });
  return [for (final (_, _, item) in found) item];
}

final _spaces = RegExp(r'\s+');

/// A word of a name: letters, digits and an apostrophe inside
/// («комп'ютерне» is one word); hyphens, quotes, brackets and spaces part
/// words («Оборотно-сальдова» is two).
final _word = RegExp(r"[\p{L}\p{N}]+(?:'[\p{L}\p{N}]+)*", unicode: true);

/// Folds [text] with [searchFold] character by character and maps every
/// position of the folded text (plus one for the end) back to [text], so that
/// ranges in the written name stay correct even if the lower case of a
/// character is longer.
///
/// Folding never shortens a character (the lower case is as long or longer, and
/// every apostrophe becomes one `'`), so if the folded text is as long as
/// [text], every position is unchanged. The whole text is therefore folded at
/// once, and only a name with a longer lower case («İ») is walked character by
/// character. A list of a thousand names is searched on every typed letter.
(String, List<int>) _foldMapped(String text) {
  final whole = searchFold(text);
  if (whole.length == text.length) {
    return (whole, List<int>.generate(text.length + 1, (i) => i));
  }
  final out = StringBuffer();
  final at = <int>[];
  var offset = 0;
  for (final rune in text.runes) {
    final ch = String.fromCharCode(rune);
    final f = searchFold(ch);
    for (var k = 0; k < f.length; k++) {
      at.add(offset);
    }
    out.write(f);
    offset += ch.length;
  }
  at.add(offset);
  return (out.toString(), at);
}

/// Sorted ranges with the overlapping and touching ones joined.
List<(int, int)> _merged(Iterable<(int, int)> ranges) {
  final sorted = ranges.toList()..sort((a, b) => a.$1.compareTo(b.$1));
  final out = <(int, int)>[];
  for (final (a, b) in sorted) {
    if (out.isNotEmpty && a <= out.last.$2) {
      final (la, lb) = out.removeLast();
      out.add((la, b > lb ? b : lb));
    } else {
      out.add((a, b));
    }
  }
  return out;
}

/// Whether the characters of [letters] come in [folded] in their order.
bool _inOrder(String folded, String letters) {
  var i = 0;
  for (var k = 0; k < letters.length; k++) {
    i = folded.indexOf(letters[k], i);
    if (i < 0) return false;
    i++;
  }
  return true;
}

/// `(start, end)` of every word of [folded].
List<(int, int)> _wordStarts(String folded) => [
  for (final m in _word.allMatches(folded)) (m.start, m.end),
];

/// Where each of [words] is in [folded]: at the start of a word of the name
/// if it is there, otherwise its first place.
List<(int, int)> _wordRanges(String folded, List<String> words) {
  final starts = {for (final (a, _) in _wordStarts(folded)) a};
  return [
    for (final w in words)
      if (w.isNotEmpty)
        () {
          var at = folded.indexOf(w);
          for (var i = at; i >= 0; i = folded.indexOf(w, i + 1)) {
            if (starts.contains(i)) {
              at = i;
              break;
            }
          }
          return (at, at + w.length);
        }(),
  ];
}

/// Splits [letters] into the beginnings of words of [folded], in order
/// ([SearchRank.wordStarts]), choosing the split that uses the most words.
/// Returns the ranges of those beginnings and the number of unused words, or
/// `null` if there is no split.
(List<(int, int)>, int)? _byWordStarts(
  String folded,
  String letters,
  List<(int, int)> spans,
) {
  if (letters.isEmpty) return null;
  final words = [for (final (a, b) in spans) (a, folded.substring(a, b))];
  // best[(pos, from)]: the most words matching letters[pos..] from word `from`
  // on, and the first step of that split; null if there is none.
  final memo = <int, (int, int, int)?>{};
  (int, int, int)? best(int pos, int from) {
    if (pos == letters.length) return (0, -1, 0);
    final key = pos * (words.length + 1) + from;
    if (memo.containsKey(key)) return memo[key];
    (int, int, int)? found;
    for (var j = from; j < words.length; j++) {
      final word = words[j].$2;
      final most = word.length < letters.length - pos
          ? word.length
          : letters.length - pos;
      for (var len = most; len >= 1; len--) {
        if (!word.startsWith(letters.substring(pos, pos + len))) continue;
        final rest = best(pos + len, j + 1);
        if (rest == null) continue;
        if (found == null || rest.$1 + 1 > found.$1) {
          found = (rest.$1 + 1, j, len);
        }
      }
    }
    return memo[key] = found;
  }

  final first = best(0, 0);
  if (first == null) return null;
  final ranges = <(int, int)>[];
  var (pos, from) = (0, 0);
  while (pos < letters.length) {
    final (_, j, len) = best(pos, from)!;
    ranges.add((words[j].$1, words[j].$1 + len));
    pos += len;
    from = j + 1;
  }
  return (ranges, words.length - first.$1);
}

/// Finds [letters] in [folded] in order, the first at the start of a word
/// ([SearchRank.letters]), at the tightest such place. Returns the ranges of
/// the found letters and the number of letters between them, or `null` if there
/// is none.
(List<(int, int)>, int)? _byLetters(
  String folded,
  String letters,
  List<(int, int)> words,
) {
  List<int>? tightest;
  for (final (start, _) in words) {
    if (folded[start] != letters[0]) continue;
    final at = <int>[start];
    var i = start + 1;
    for (var k = 1; k < letters.length && i <= folded.length; k++) {
      final next = folded.indexOf(letters[k], i);
      if (next < 0) break;
      at.add(next);
      i = next + 1;
    }
    if (at.length < letters.length) continue;
    if (tightest == null ||
        at.last - at.first < tightest.last - tightest.first) {
      tightest = at;
    }
  }
  if (tightest == null) return null;
  final spread = tightest.last - tightest.first + 1 - letters.length;
  return ([for (final p in tightest) (p, p + 1)], spread);
}
