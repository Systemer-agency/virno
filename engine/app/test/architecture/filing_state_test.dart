import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';

/// The filing state of a report belongs to the server (`regforms::filing`): the
/// journal of submissions is its only home, and `regforms.form.list` (the cells
/// of the grid), `regforms.calendar.list` and `extra.filing` of a declaration
/// give the judged state. A grid that painted the cells itself from the latest
/// exported file (`regStatusOf`, `latestSubmissions`) would keep a declaration
/// marked filed in its document, or a report marked in the calendar, as «не
/// подано». So nothing in `lib/` brings those back, and the screens of
/// `regforms` switch over no state code as a string: the states are the enums
/// generated from `rpc.discover` (`RegformFilingKind`, `RegformFilingOrigin`,
/// `server_enums.g.dart`).
List<String> filingStateViolations(String path, String source) {
  final regforms = path.contains('/features/regforms/');
  return [
    if (RegExp(r'\b(regStatusOf|latestSubmissions)\b').hasMatch(source))
      '$path: paints the state of the filing from the rows of the journal, '
          'not the server\'s',
    if (regforms &&
        RegExp(
          r"""['"](ACCEPTED|REJECTED|EXPORTED|FILED|NOT_FILED|NOT_EXPORTED|OVERDUE|BEFORE_START)['"]\s*(=>|\|\||\})""",
        ).hasMatch(source))
      '$path: switches over a code of a state as a string',
    if (regforms &&
        RegExp(
          r"""(==|!=)\s*['"](FILED|NOT_FILED|OVERDUE|EXPORTED|NOT_EXPORTED|BEFORE_START)['"]""",
        ).hasMatch(source))
      '$path: compares a state with a code as a string',
  ];
}

void main() {
  test('lib/ shows the state of the filing the server judged', () {
    final violations = [
      for (final (path, source) in dartSources('lib'))
        ...filingStateViolations(path, source),
    ];
    expect(violations, isEmpty);
  });

  test('the scanner finds a state painted by the client', () {
    expect(
      filingStateViolations(
        'lib/features/regforms/x.dart',
        'final s = regStatusOf(latest[(f, p, null)]);',
      ),
      hasLength(1),
    );
    expect(
      filingStateViolations(
        'lib/features/regforms/x.dart',
        "StatusTone t(String s) => switch (s) { 'FILED' => ok, _ => no };",
      ),
      hasLength(1),
    );
    expect(
      filingStateViolations(
        'lib/features/regforms/x.dart',
        "if (l.state == 'NOT_FILED') {}",
      ),
      hasLength(1),
    );
    expect(
      filingStateViolations(
        'lib/features/regforms/x.dart',
        'final tone = l.state.tone;',
      ),
      isEmpty,
    );
  });
}
