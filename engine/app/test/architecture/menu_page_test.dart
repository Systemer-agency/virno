// Architecture guard for the pages of menu sections: a section route builds
// `MenuPage` (core/ui/page_transition), not go_router's `NoTransitionPage`.
// While an object page comes in over it, a `NoTransitionPage` changes its tree
// at the start and the end of the transition, so the whole page underneath is
// rebuilt in the first frame of the motion (45–60 ms of a 16 ms frame for a
// journal of documents).
//
// Like the other guards, the scanner reads the source with comments and string
// contents blanked out (source_scanner.dart).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

final _noTransition = RegExp(r'(?<![\w.])NoTransitionPage\b');

/// `NoTransitionPage` in [source] of [path]: «path:line».
List<String> scan(String path, String source) {
  final src = blankCommentsAndStrings(source);
  return [
    for (final m in _noTransition.allMatches(src))
      '$path:${'\n'.allMatches(src.substring(0, m.start)).length + 1}',
  ];
}

void main() {
  test('the pages of the sections of the menu are MenuPage, not '
      'NoTransitionPage', () {
    final sources = libSources().toList();
    expect(sources, isNotEmpty);
    expect(
      [for (final (p, s) in sources) ...scan(p, s)],
      isEmpty,
      reason:
          'A route of a section builds MenuPage '
          '(lib/core/ui/page_transition/page_transition.dart)',
    );
  });

  test('the scanner finds NoTransitionPage and lets comments through', () {
    const source = '''
// a NoTransitionPage in a comment
final a = NoTransitionPage(child: x);
final b = MenuPage(child: x);
final c = 'NoTransitionPage';
''';
    expect(scan('lib/a.dart', source), ['lib/a.dart:2']);
  });
}
