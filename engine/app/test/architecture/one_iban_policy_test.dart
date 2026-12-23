import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';

/// The single IBAN policy: the client checks an IBAN only by the LIVR rules of
/// the server's schema (`lib/core/validation/iban.dart`, the rule `iban` of the
/// `livr` package). No other place in `lib/` computes the mod 97 checksum or
/// warns about an IBAN with its own function: five such checks of differing
/// strictness would disagree.
List<String> ibanPolicyViolations(String path, String source) {
  if (path.endsWith('lib/core/validation/iban.dart') ||
      path.endsWith('lib/core/validation/livr_messages.dart')) {
    return const [];
  }
  return [
    if (RegExp(r'%\s*97\b|remainder\(\s*97\s*\)').hasMatch(source))
      '$path: a mod 97 checksum of its own',
    if (RegExp(
      r'\biban(Warning|Valid|IsValid|Ok)\b',
      caseSensitive: false,
    ).hasMatch(source))
      '$path: an IBAN check of its own',
  ];
}

void main() {
  test('lib/ checks an IBAN only by the LIVR rules', () {
    final violations = [
      for (final (path, source) in dartSources('lib'))
        ...ibanPolicyViolations(path, source),
    ];
    expect(violations, isEmpty);
  });

  test('the scanner finds a check of its own', () {
    expect(
      ibanPolicyViolations('lib/x.dart', 'final r = n % 97;'),
      hasLength(1),
    );
    expect(
      ibanPolicyViolations('lib/x.dart', 'String? ibanWarning(String s)'),
      hasLength(1),
    );
    expect(
      ibanPolicyViolations('lib/core/validation/iban.dart', '% 97'),
      isEmpty,
    );
  });
}
