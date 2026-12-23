// Architecture guard for router state: a page does not read `GoRouterState.of`
// / `maybeOf`. They depend on `ModalRoute.of` (every aspect) and on the
// registry of go_router states, so a widget that has called them even once is
// rebuilt on every address change and whenever a page comes over it or leaves:
// the journal of documents under the form that opened, a catalog item card, the
// help. The route gives the page what it needs from the address
// (`DocumentJournalPage.query`, `CatalogItemPage.query`); the address at the
// moment of an action is `routerLocation` (core/ui/actions/push_page).
//
// Like the other guards, the scanner reads the source with comments and string
// contents blanked out (source_scanner.dart).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

final _routerState = RegExp(r'(?<![\w.])GoRouterState\s*\.\s*(of|maybeOf)\b');

/// `GoRouterState.of` / `maybeOf` in [source] of [path]: «path:line».
List<String> scan(String path, String source) {
  final src = blankCommentsAndStrings(source);
  return [
    for (final m in _routerState.allMatches(src))
      '$path:${'\n'.allMatches(src.substring(0, m.start)).length + 1}',
  ];
}

void main() {
  test('no page reads the state of the router with a dependency', () {
    final sources = libSources().toList();
    expect(sources, isNotEmpty);
    expect(
      [for (final (p, s) in sources) ...scan(p, s)],
      isEmpty,
      reason:
          'The route gives the page what it needs of the address; the '
          'address at an action is routerLocation '
          '(lib/core/ui/actions/push_page.dart)',
    );
  });

  test(
    'the scanner finds both calls and lets comments and strings through',
    () {
      const source = '''
// GoRouterState.of(context) in a comment
final a = GoRouterState.of(context).uri;
final b = GoRouterState.maybeOf(context);
final c = 'GoRouterState.of(context)';
final d = state.uri; // a route builder's own state
''';
      expect(scan('lib/a.dart', source), ['lib/a.dart:2', 'lib/a.dart:3']);
    },
  );
}
