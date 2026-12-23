// The arrows in a text field move the caret. A `Shortcuts` over a text field
// that maps them to a focus intent is closer to the focus than the text keys of
// the app and takes them: the field handles `DirectionalFocusIntent` itself and
// does nothing, and `NextFocusIntent` / `PreviousFocusIntent` take the focus
// out of the text. So the arrows move the focus only through `ArrowFocus`
// (`lib/core/ui/ds/dialogs/arrow_focus/`), which steps aside for a text field;
// no other file under `lib/` maps an arrow key to a focus intent.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

const _home = 'lib/core/ui/ds/dialogs/arrow_focus/arrow_focus.dart';

final _arrow = RegExp(r'LogicalKeyboardKey\.arrow(Up|Down|Left|Right)\b');
final _focusIntent = RegExp(
  r'\b(DirectionalFocusIntent|NextFocusIntent|PreviousFocusIntent)\s*\(',
);

/// `file:line` of every focus intent in a file that names an arrow key.
List<Violation> _violations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  if (!_arrow.hasMatch(code)) return const [];
  return [
    for (final m in _focusIntent.allMatches(code))
      Violation(
        path,
        lineOf(code, m.start),
        '${m.group(1)} поруч зі стрілками: стрілки переводять фокус лише '
        'через ArrowFocus (у текстовому полі вони — курсору, #45)',
      ),
  ];
}

void main() {
  test('only ArrowFocus maps the arrows to a focus intent', () {
    final found = <Violation>[];
    var home = false;
    for (final (path, src) in libSources()) {
      if (path == _home) {
        home = true;
        continue;
      }
      found.addAll(_violations(path, src));
    }
    expect(home, isTrue, reason: '$_home не знайдено');
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner: an arrow mapped to a focus intent is found, comments '
      'and strings do not count', () {
    const mapped = '''
const keys = {
  SingleActivator(LogicalKeyboardKey.arrowDown): NextFocusIntent(),
};
''';
    const commented = '''
// LogicalKeyboardKey.arrowDown → NextFocusIntent()
const label = 'LogicalKeyboardKey.arrowUp DirectionalFocusIntent(';
''';
    const tabOnly = '''
const keys = {SingleActivator(LogicalKeyboardKey.tab): NextFocusIntent()};
''';
    expect(_violations('lib/a.dart', mapped), hasLength(1));
    expect(_violations('lib/a.dart', commented), isEmpty);
    expect(_violations('lib/a.dart', tabOnly), isEmpty);
  });
}
