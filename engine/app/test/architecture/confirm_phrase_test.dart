// A text that the user has to retype is shown so that it can be selected and
// copied («Діалоги»). A widget that checks the typed name of a database
// (`confirmMatchesName`), for the delete, the restore from a copy or the reset,
// builds the sample with «Копіювати» (`DsConfirmPhrase`, through
// `confirmBaseNamePhrase` for the name of a database), not its own sentence
// «введіть назву бази: «…»».
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The calls that build the sample.
const _builders = ['DsConfirmPhrase', 'confirmBaseNamePhrase'];

/// `file:line` of every class of [src] that checks the typed name and does
/// not build the sample.
List<Violation> _violations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  final out = <Violation>[];
  for (final m in RegExp(r'\bclass\s+(\w+)[^{;]*\{').allMatches(code)) {
    final open = m.end - 1;
    final body = code.substring(open, closingOf(code, open));
    if (callsOf(body, 'confirmMatchesName').isEmpty) continue;
    if (_builders.any((b) => callsOf(body, b).isNotEmpty)) continue;
    out.add(
      Violation(
        path,
        lineOf(code, m.start),
        '${m.group(1)} перевіряє набрану назву (confirmMatchesName), але не '
        'показує її зразком з «Копіювати» — DsConfirmPhrase / '
        'confirmBaseNamePhrase',
      ),
    );
  }
  return out;
}

void main() {
  test('a confirmation by a typed name shows the name to copy', () {
    final found = <Violation>[];
    var checked = 0;
    for (final (path, src) in libSources()) {
      final code = blankCommentsAndStrings(src);
      if (callsOf(code, 'confirmMatchesName').isEmpty) continue;
      checked++;
      found.addAll(_violations(path, src));
    }
    expect(found, isEmpty, reason: found.join('\n'));
    // Checks that the scan sees the dialogs of the databases and of the reset
    // at all.
    expect(checked, greaterThanOrEqualTo(2));
  });

  test('the scanner: a class without the sample fails, with it passes', () {
    const bad = '''
class _A extends State<A> {
  bool get ok => confirmMatchesName(typed, name);
  Widget build(BuildContext c) => Text('Введіть «\$name»');
}
''';
    const good = '''
class _B extends State<B> {
  bool get ok => confirmMatchesName(typed, name);
  Widget build(BuildContext c) => confirmBaseNamePhrase(name);
}
class _C extends State<C> {
  Widget build(BuildContext c) => DsConfirmPhrase(lead: 'x', phrase: name);
}
''';
    expect(_violations('bad.dart', bad).map((v) => v.line), [1]);
    expect(_violations('good.dart', good), isEmpty);
  });
}
