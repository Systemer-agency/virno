// The client sorts lists in Ukrainian alphabetical order with a single
// comparator, `compareUk` (`lib/core/ui/grid_sort.dart`), the twin of the
// server's sort key (`engine::catalog::uk_sort_key`): by character codes «і»,
// «ї», «є», «ґ» would come after «я» («Іваненко» after «Яценко»).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Names compared as strings: `a.name.compareTo(b.name)`, also in lower case.
final _raw = RegExp(
  r'\b(\w*[nN]ame|label|title|display|repr)\b\s*(?:\.toLowerCase\(\)\s*)?\.compareTo\(',
);

List<Violation> _violations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  return [
    for (final m in _raw.allMatches(code))
      Violation(
        path,
        lineOf(code, m.start),
        'порівняння назв через ${m.group(1)}.compareTo() ставить «І», «Ї», '
        '«Є», «Ґ» після «Я»: compareUk (core/ui/grid_sort.dart)',
      ),
  ];
}

void main() {
  test('every list of names of the client is sorted by compareUk', () {
    final found = <Violation>[
      for (final (path, src) in libSources()) ..._violations(path, src),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner: names compared as strings are found, other keys and '
      'comments are not', () {
    List<int> lines(String src) => [
      for (final v in _violations('x.dart', src)) v.line,
    ];
    expect(lines('v.sort((a, b) => a.label.compareTo(b.label));'), [1]);
    expect(
      lines('x;\na.fullName\n    .toLowerCase()\n    .compareTo(b.fullName);'),
      [2],
    );
    expect(lines('compareUk(a.label, b.label)'), isEmpty);
    expect(lines('a.code.compareTo(b.code)'), isEmpty);
    expect(lines('// a.name.compareTo(b.name)'), isEmpty);
  });
}
