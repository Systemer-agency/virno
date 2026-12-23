// The figures of «Головна» and of the waybill come from the server: «Ключові
// залишки» are `report.keyBalance.list` (the balances expanded by analytics,
// the money of 30 + 31, the balance of 00), and the fuel overrun and saving are
// `overNormQty` / `economyQty` of the header of `fuel.waybill`. The client of
// these zones only shows them: no arithmetic on amounts or quantities. The zone
// has no allow-list: a figure that the screen needs and the server does not
// give has to be requested from the server.
import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';
import 'source_scanner.dart';

/// The files where the client computes no accounting figure.
bool inServerFiguresZone(String path) =>
    path.startsWith('lib/features/dashboard/') ||
    path.split('/').last.startsWith('waybill_norm_panel') &&
        path.startsWith('lib/features/fuel/');

/// Patterns that compute a figure: a decimal added or compared, a number parsed
/// out of a wire value, summed columns of a trial balance, a balance made from
/// a report.
final _rules = <(RegExp, String)>[
  (RegExp(r'\bDecimal\b'), 'Decimal (arithmetic over amounts or quantities)'),
  (
    RegExp(r'\b(double|num|int|BigInt)\s*\.\s*(tryParse|parse)\b'),
    'a number parsed out of a value of the server',
  ),
  (
    RegExp(r'\b(closeDr|closeCr|openDr|openCr|turnoverDr|turnoverCr)\b'),
    'the columns of a trial balance read to compute a balance',
  ),
  (RegExp(r'\bfromReport\b'), 'a balance computed from a report'),
];

/// The violations of [source] at [path] (comments are not code).
List<String> serverFiguresViolations(String path, String source) {
  if (!inServerFiguresZone(path)) return const [];
  final code = blankComments(source);
  return [
    for (final (re, what) in _rules)
      for (final m in re.allMatches(code))
        '$path:${lineOf(code, m.start)}: $what — the number must come from '
            'the server (report.keyBalance.list, the header of fuel.waybill); '
            'the client only shows it',
  ];
}

void main() {
  test('«Головна» and the waybill panel compute no accounting figure', () {
    final violations = [
      for (final (path, source) in dartSources('lib'))
        ...serverFiguresViolations(path, source),
    ];
    expect(violations, isEmpty, reason: violations.join('\n'));
  });

  test('the scanner finds a figure computed in the zone', () {
    const dash = 'lib/features/dashboard/dashboard_data.dart';
    expect(
      serverFiguresViolations(dash, 'final m = cash.debit - Decimal.zero;'),
      hasLength(1),
    );
    expect(
      serverFiguresViolations(dash, "read(r.cells, 'closeDr')"),
      hasLength(1),
    );
    expect(
      serverFiguresViolations(dash, 'AccountBalance.fromReport(a, r)'),
      hasLength(1),
    );
    expect(
      serverFiguresViolations(dash, "final x = double.tryParse(v ?? '');"),
      hasLength(1),
    );
    expect(
      serverFiguresViolations(
        'lib/features/fuel/waybill_norm_panel.dart',
        'Decimal get over => actual - norm;',
      ),
      hasLength(1),
    );
    // A comment is not code; another zone is not this rule's.
    expect(serverFiguresViolations(dash, '// Decimal of closeDr'), isEmpty);
    expect(
      serverFiguresViolations('lib/features/vat/vat_page.dart', 'Decimal.zero'),
      isEmpty,
    );
  });
}
