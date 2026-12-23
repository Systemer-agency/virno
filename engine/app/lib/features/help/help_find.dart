import '../../core/format/search_text.dart';

/// A query of the search within the open help page (Ctrl+F), built once for
/// every piece of the page: a book page has hundreds of tables, and each typed
/// letter counts the matches in all of them.
///
/// The matching rule is that of every search in the client ([searchFold]): case
/// and the way the apostrophe is written do not matter («компʼютер» finds
/// «Комп'ютер»). A run of spaces in the query matches any run of spaces and
/// line breaks in the text, so a phrase is found across a line end of the
/// Markdown source. A blank query matches nothing.
final class FindPattern {
  FindPattern(String query) : _re = _compile(query);

  final RegExp? _re;

  static RegExp? _compile(String query) {
    final words = searchFold(query.trim())
        .split(RegExp(r'\s+'))
        .where((w) => w.isNotEmpty)
        .toList();
    if (words.isEmpty) return null;
    return RegExp(words.map(RegExp.escape).join(r'\s+'));
  }

  /// Whether the query is blank: it finds nothing.
  bool get isBlank => _re == null;

  /// Where the query occurs in [folded], a text made by [foldForFind]:
  /// non-overlapping `[start, end)` ranges in order, which are also the ranges
  /// in the text as written.
  List<(int, int)> rangesInFolded(String folded) {
    final re = _re;
    if (re == null || folded.isEmpty) return const [];
    return [
      for (final m in re.allMatches(folded))
        if (m.end > m.start) (m.start, m.end),
    ];
  }

  /// How many times the query occurs in [folded] ([rangesInFolded]).
  int countInFolded(String folded) {
    final re = _re;
    if (re == null || folded.isEmpty) return 0;
    return re.allMatches(folded).length;
  }

  /// Where the query occurs in [text] as written.
  List<(int, int)> rangesIn(String text) => rangesInFolded(foldForFind(text));
}

/// Where [query] occurs in [text]: non-overlapping `[start, end)` ranges in
/// order ([FindPattern]).
List<(int, int)> findRanges(String text, String query) =>
    FindPattern(query).rangesIn(text);

/// How many times [query] occurs in [text] ([findRanges]).
int findCount(String text, String query) =>
    FindPattern(query).countInFolded(foldForFind(text));

/// [text] folded by [searchFold] with each character in its original position:
/// a character whose lower case is longer (`İ`) stays as it is, so the ranges
/// found in the result are ranges of [text]. The reader keeps the result for
/// each piece of the page, so a typed letter does not fold the whole page
/// again.
String foldForFind(String text) {
  final folded = searchFold(text);
  if (folded.length == text.length) return folded;
  final out = StringBuffer();
  for (final rune in text.runes) {
    final c = String.fromCharCode(rune);
    final f = searchFold(c);
    out.write(f.length == c.length ? f : c);
  }
  return out.toString();
}
