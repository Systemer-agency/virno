// The client's analyzer options keep the rules for the generated enums:
// `strict-inference: true` and the lints `no_default_cases` and
// `exhaustive_cases`. A switch over a generated enum of the server is
// exhaustive only while `default` is forbidden in it, so a config that drops a
// rule, turns it off or ignores its diagnostic fails this test.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// What [yaml] (an `analysis_options.yaml`) lacks of the rules above.
List<String> missingAnalyzerRules(String yaml) {
  final text = yaml.replaceAll(RegExp(r'#[^\n]*'), '');
  final out = <String>[];
  if (!RegExp(
    r'^\s+strict-inference:\s*true\s*$',
    multiLine: true,
  ).hasMatch(text)) {
    out.add('analyzer.language.strict-inference: true');
  }
  for (final lint in const ['no_default_cases', 'exhaustive_cases']) {
    final listed = RegExp(
      '^\\s+-\\s*$lint\\s*\$|^\\s+$lint:\\s*true\\s*\$',
      multiLine: true,
    ).hasMatch(text);
    final off = RegExp(
      '^\\s+$lint:\\s*(false|ignore|info)\\s*\$',
      multiLine: true,
    ).hasMatch(text);
    if (!listed || off) out.add('linter.rules: $lint');
  }
  return out;
}

void main() {
  test('analysis_options.yaml keeps strict-inference, no_default_cases and '
      'exhaustive_cases', () {
    final missing = missingAnalyzerRules(
      File('analysis_options.yaml').readAsStringSync(),
    );
    expect(missing, isEmpty, reason: missing.join('\n'));
  });

  test('the scanner', () {
    const whole = '''
analyzer:
  language:
    strict-inference: true
linter:
  rules:
    - exhaustive_cases
    - no_default_cases
''';
    expect(missingAnalyzerRules(whole), isEmpty);
    expect(
      missingAnalyzerRules(
        whole.replaceFirst('strict-inference: true', 'strict-inference: false'),
      ),
      ['analyzer.language.strict-inference: true'],
    );
    expect(
      missingAnalyzerRules(whole.replaceFirst('    - no_default_cases\n', '')),
      ['linter.rules: no_default_cases'],
    );
    expect(
      missingAnalyzerRules('$whole  errors:\n    exhaustive_cases: ignore\n'),
      ['linter.rules: exhaustive_cases'],
    );
    expect(
      missingAnalyzerRules(
        whole.replaceFirst(
          '    - exhaustive_cases',
          '    # - exhaustive_cases',
        ),
      ),
      ['linter.rules: exhaustive_cases'],
    );
  });
}
