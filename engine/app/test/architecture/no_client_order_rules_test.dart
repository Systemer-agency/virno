// `no-client-order-rules`: the server decides the order of the work.
// `closing.plan.get` gives the closing plan: «Закрити місяць» shows it step by
// step, and `closing.plan.step` runs its next step. A client that builds its
// own list of months and calls `closing.month.close` in a loop gets the order
// wrong: if `monthsToClose` adds the months «потребує перезакриття» to «Закрити
// 12 місяців», the server rejects the first month.
//
// So nothing in `lib/` lists the months to close or reopen (a name
// `monthsToClose` / `monthsToReopen`, or a function that returns `List<Period>`
// / `Iterable<Period>` built from the closing state: `isClosed`,
// `isBeforeStart`, `needsReclose`, a `ClosingMonthStatus`), and only the plan
// runner (`lib/features/closing/closing_plan.dart`) calls the closing or the
// reopening of a month. Zero violations everywhere, with no pending zone.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The words for the closing state of a month.
final _closingState = RegExp(
  r'\b(isClosed|isBeforeStart|needsReclose|ClosingMonthStatus\.\w+)\b',
);

/// The functions of [code] returning a list of periods: the line, the name
/// and the body (`{…}` or `=> …;`).
Iterable<(int, String, String)> periodListFunctions(String code) sync* {
  for (final m in RegExp(
    r'(?<![\w.])(?:List|Iterable)<Period>\s+([A-Za-z_]\w*)\s*\(',
  ).allMatches(code)) {
    final params = closingOf(code, m.end - 1);
    var k = params + 1;
    while (k < code.length && RegExp(r'\s').hasMatch(code[k])) {
      k++;
    }
    if (code.startsWith('async', k) || code.startsWith('sync', k)) {
      k = code.indexOf(RegExp(r'[{=]'), k);
      if (k < 0) continue;
    }
    final String body;
    if (code.startsWith('{', k)) {
      body = code.substring(k, closingOf(code, k));
    } else if (code.startsWith('=>', k)) {
      final end = code.indexOf(';', k);
      body = code.substring(k, end < 0 ? code.length : end);
    } else {
      continue; // a declaration without a body, a parameter
    }
    yield (lineOf(code, m.start), m[1]!, body);
  }
}

List<String> closingOrderViolations(String path, String source) {
  final code = blankComments(source);
  return [
    if (RegExp(r'\bmonthsTo(Close|Reopen)\b').hasMatch(code))
      '$path: a list of months to close or reopen of its own',
    if (RegExp(r"""['"]closing\.month\.(close|reopen)['"]""").hasMatch(code))
      '$path: calls the closing or the reopening of a month itself, '
          'not by the plan of the server',
    if (RegExp(r'\.(closeMonth|reopenMonth)\(').hasMatch(code))
      '$path: closes or reopens a month itself, not by the plan',
    for (final (line, name, body) in periodListFunctions(code))
      if (_closingState.hasMatch(body))
        '$path:$line: $name(…) builds the order of the months from the state '
            'of the closing — the plan is the server\'s (closing.plan.get)',
  ];
}

void main() {
  test('no-client-order-rules: lib/ closes and reopens months only by the '
      'plan of the server', () {
    final violations = [
      for (final (path, source) in libSources())
        ...closingOrderViolations(path, source),
    ];
    expect(violations, isEmpty, reason: violations.join('\n'));
  });

  test('the scanner finds an order rule and a loop of its own', () {
    expect(
      closingOrderViolations(
        'lib/x.dart',
        'List<Period> monthsToClose(ClosingYearStatus s, Period t)',
      ),
      hasLength(1),
    );
    expect(
      closingOrderViolations(
        'lib/x.dart',
        "for (final p in months) { await rpc.call('closing.month.close', {}); }",
      ),
      hasLength(1),
    );
    expect(
      closingOrderViolations(
        'lib/x.dart',
        'for (final p in seq) { await api.closeMonth(org, p); }',
      ),
      hasLength(1),
    );
    expect(
      closingOrderViolations(
        'lib/x.dart',
        'Iterable<Period> pending(Year y) sync* {\n'
            '  for (final m in y.months) if (!m.isClosed) yield m.period;\n}',
      ),
      [
        'lib/x.dart:1: pending(…) builds the order of the months from the '
            "state of the closing — the plan is the server's (closing.plan.get)",
      ],
    );
    expect(
      closingOrderViolations(
        'lib/x.dart',
        'List<Period> get all => [];\n'
            'List<Period> quarter(Period p) => [for (final m in p.q) m];',
      ),
      isEmpty,
    );
    expect(
      closingOrderViolations(
        'lib/features/closing/closing_api.dart',
        "_map('closing.plan.step', {}) // monthsToClose no more",
      ),
      isEmpty,
    );
  });
}
