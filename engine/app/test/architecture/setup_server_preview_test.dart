import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';

/// The wizard «Нова організація» shows what the server posts (rule
/// `no-client-accounting` for the wizard): «Підсумок», the control of 00 on
/// «Залишки» and the values under the rows (the hryvnia amount of a currency,
/// the VAT of an advance) are the response of `setup.preview`, which runs the
/// same code as `org.create`. A Dart copy of the entries (`balanceEntries`,
/// `balanceControl`) would compute them differently: a typed 0 of «ПДВ з авансу
/// (643)» would not be sent (`draftNonZero`), and the control would miss the
/// VAT of the advances, the currency debts and the second document of a ФОП. So
/// the code of the wizard and of the module parts in it computes no amount: no
/// copy of the entries or of the control, no VAT of an advance, no hryvnia
/// amount of a currency, no arithmetic on an amount of the draft, and an amount
/// in a core row is sent as entered (no `draftNonZero` there).
List<String> setupAccountingViolations(String path, String source) {
  final wizard =
      path.contains('lib/features/setup/') ||
      RegExp(r'lib/features/[a-z_]+/[a-z_]+_setup/').hasMatch(path);
  // Matches the shape of the code, not a name: a draft amount used in
  // arithmetic, nested calls included (`draftAmount(d.get('x')) * rate`),
  // anywhere in lib/.
  final arithmetic = arithmeticOnDraftAmount(source);
  if (!wizard) {
    return [
      if (arithmetic)
        '$path: arithmetic on an amount of the draft (the server computes it)',
    ];
  }
  return [
    if (arithmetic)
      '$path: arithmetic on an amount of the draft (the server computes it)',
    for (final (pattern, what) in _rules)
      if (pattern.hasMatch(source)) '$path: $what',
    if (path.contains('lib/features/setup/') &&
        RegExp(r'\bdraftNonZero\(').allMatches(source).length >
            (path.endsWith('setup_logic.dart') ? 1 : 0))
      '$path: an amount of a row of the core goes as entered (draftEntered), '
          'a typed 0 too — no draftNonZero',
  ];
}

final _rules = <(RegExp, String)>[
  (
    RegExp(r'\b(balanceEntries|balanceEntry|BalanceEntry|balanceControl)\b'),
    'a copy of the entries or of the control of 00 of «Введення залишків» '
        '(setup.preview gives them)',
  ),
  (
    RegExp(r'\b(vatFromAdvance|advanceVatOf|vatShareOf|cashRowUah)\b'),
    'the VAT of an advance or the hryvnias of a currency computed by the '
        'client (setup.preview derived)',
  ),
  (
    RegExp(r'\b(nbuRates|vatRate)\b'),
    'a rate kept to compute an amount (the server counts at its rates)',
  ),
  (RegExp(r'\.rescale\('), 'rounding of an amount computed by the client'),
];

/// Whether [source] uses a call of `draftAmount(…)` in arithmetic: an operator
/// `+ - * /` right before the call or right after its closing parenthesis
/// (counting the parentheses inside it), a `//` comment aside.
bool arithmeticOnDraftAmount(String source) {
  bool op(String c) => c == '+' || c == '-' || c == '*' || c == '/';
  for (final m in RegExp(r'\bdraftAmount\(').allMatches(source)) {
    final before = source.substring(0, m.start).trimRight();
    if (before.isNotEmpty &&
        op(before[before.length - 1]) &&
        !before.endsWith('//')) {
      return true;
    }
    var depth = 0;
    var i = m.end - 1;
    for (; i < source.length; i++) {
      if (source[i] == '(') depth++;
      if (source[i] == ')' && --depth == 0) break;
    }
    final after = source.substring(i + 1).trimLeft();
    if (after.isNotEmpty && op(after[0]) && !after.startsWith('//')) {
      return true;
    }
  }
  return false;
}

void main() {
  test('the wizard computes no amount: setup.preview shows the server\'s', () {
    final violations = [
      for (final (path, source) in dartSources('lib'))
        ...setupAccountingViolations(path, source),
    ];
    expect(violations, isEmpty);
  });

  test('the scanner finds a copy of the accounting of the server', () {
    expect(
      setupAccountingViolations(
        'lib/features/setup/x.dart',
        'final c = balanceControl(d);',
      ),
      hasLength(1),
    );
    expect(
      setupAccountingViolations(
        'lib/features/payroll/payroll_setup/payroll_setup.dart',
        "entries: (d) => balanceEntry('00', '661', r['amount'], ''),",
      ),
      hasLength(1),
    );
    expect(
      setupAccountingViolations(
        'lib/features/setup/setup_wizard_page/balances_step.dart',
        "final uah = draftAmount(r['amountCur']) * rate;",
      ),
      hasLength(1),
    );
    expect(
      setupAccountingViolations(
        'lib/features/setup/setup_logic.dart',
        'bool draftNonZero(Object? v) => true;\n'
            "if (draftNonZero(r['advanceVat'])) 'advanceVat': x,",
      ),
      hasLength(1),
    );
    // A nested call, anywhere in lib/
    expect(
      setupAccountingViolations(
        'lib/core/format/x.dart',
        "final uah = draftAmount(d.get('x')) * rate;",
      ),
      hasLength(1),
    );
    expect(
      arithmeticOnDraftAmount(
        "final a = draftAmount(r['debt']) == Decimal.zero;",
      ),
      isFalse,
    );
    // The definition for the parts of the modules is not a use.
    expect(
      setupAccountingViolations(
        'lib/features/setup/setup_logic.dart',
        'bool draftNonZero(Object? v) => draftAmount(v) != Decimal.zero;',
      ),
      isEmpty,
    );
    // Outside the wizard only the form of the rule looks.
    expect(
      setupAccountingViolations(
        'lib/features/closing/closing_page.dart',
        'final c = balanceControl(d);',
      ),
      isEmpty,
    );
  });
}
