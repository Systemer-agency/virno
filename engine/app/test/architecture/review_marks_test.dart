import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';

/// «(перевірити)» marks a norm not yet checked against its source: a developer
/// note, kept in comments and accounting scenarios. A text the accountant reads
/// never carries it (for example, the note of the wizard's «Система
/// оподаткування» must not end with «(перевірити)»).
List<String> reviewMarkViolations(String path, String source) {
  final found = <String>[];
  final lines = source.split('\n');
  for (final (i, line) in lines.indexed) {
    final code = line.trimLeft();
    if (code.startsWith('//')) continue;
    // This finds the mark, not the verb («Сформувати, перевірити й
    // завантажити»).
    final at = line.indexOf(RegExp(r'перевірити\)'));
    if (at < 0) continue;
    // Inside a string literal on this line: there is a quote before the mark
    // and no comment between them.
    final quote = line.lastIndexOf(RegExp('[\'"]'), at);
    if (quote < 0) continue;
    if (line.substring(quote, at).contains('//')) continue;
    found.add('$path:${i + 1}: «(перевірити)» in a text for the user');
  }
  return found;
}

void main() {
  test('no text of lib/ shows «(перевірити)» to the accountant', () {
    final violations = [
      for (final (path, source) in dartSources('lib'))
        ...reviewMarkViolations(path, source),
    ];
    expect(violations, isEmpty);
  });

  test('the scanner tells a text from a comment', () {
    expect(
      reviewMarkViolations('lib/x.dart', "  'ст. 137 ПКУ (перевірити).',"),
      hasLength(1),
    );
    expect(
      reviewMarkViolations('lib/x.dart', '  // п. 291.5 ПКУ (перевірити)'),
      isEmpty,
    );
    expect(
      reviewMarkViolations('lib/x.dart', "  f('a'); // ПКУ (перевірити)"),
      isEmpty,
    );
  });
}
