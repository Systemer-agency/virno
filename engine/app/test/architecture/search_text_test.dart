// One rule for every search of the client (`lib/core/format/search_text.dart`):
// typed text is compared with names through `searchFold`, so neither the case
// nor the way the apostrophe is written («Компʼютерне», «Комп’ютерне»,
// «Комп'ютерне») matters. A search that lowercases on its own
// (`name.toLowerCase().contains(q)`) misses the apostrophe: it must use
// `searchFold`, `searchContains` or `searchStartsWith`.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

final _search = RegExp(r'\.toLowerCase\(\)\s*\.(contains|startsWith)\(');

/// `file:line: a search by toLowerCase` of [src].
List<Violation> _violations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  return [
    for (final m in _search.allMatches(code))
      Violation(
        path,
        lineOf(code, m.start),
        'пошук через toLowerCase().${m.group(1)} не зводить апострофи '
        '(ʼ ’ \'): порівнюйте searchFold / searchContains / searchStartsWith '
        '(core/format/search_text.dart)',
      ),
  ];
}

void main() {
  test('every search of the client compares by searchFold', () {
    final found = <Violation>[];
    for (final (path, src) in libSources()) {
      found.addAll(_violations(path, src));
    }
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner: a search by toLowerCase is found, comments and strings '
      'are not', () {
    List<int> lines(String src) => [
      for (final v in _violations('x.dart', src)) v.line,
    ];
    expect(lines('a.toLowerCase().contains(q)'), [1]);
    expect(lines('x;\na.name\n    .toLowerCase()\n    .startsWith(q)'), [3]);
    expect(lines('searchFold(a).contains(q)'), isEmpty);
    expect(lines('a.toLowerCase() == b.toLowerCase()'), isEmpty);
    expect(
      lines(
        '// a.toLowerCase().contains(q)\nf("a.toLowerCase().contains(q)");',
      ),
      isEmpty,
    );
  });
}
