import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';

/// A harness holds state and actions, but no checks: no `expect(`,
/// `expectLater(`, `fail(`, `markTestSkipped(` in `test/harness_core/**` and
/// `**/*_harness.dart`. Nor does it read private types through `as dynamic` or
/// `runtimeType` comparisons: it reads a public getter or a semantic key of the
/// widget.
void main() {
  test('harnesses hold no checks and no dynamic reads', () {
    final violations = [
      for (final (path, source) in dartSources('test'))
        ...harnessPurityViolations(path, source),
    ];
    expect(violations.map((v) => '$v'), isEmpty);
  });

  group('the scanner', () {
    List<String> scan(String path, String src) =>
        harnessPurityViolations(path, src).map((v) => v.message).toList();

    test('finds checks and dynamic reads', () {
      const src = '''
class XHarness extends Harness {
  void a() => expect(1, 1);
  Future<void> b() => expectLater(f, completes);
  void c() => fail('no');
  int get d => (w as dynamic).value as int;
  bool get e => w.runtimeType.toString() == '_Private';
}
''';
      expect(scan('test/features/x/x_harness.dart', src), [
        'expect( in a harness',
        'expectLater( in a harness',
        'fail( in a harness',
        'dynamic/runtimeType read',
        'dynamic/runtimeType read',
      ]);
      expect(scan('test/harness_core/core.dart', src), hasLength(5));
    });

    test('skips comments, strings, members and tests', () {
      const src = '''
// expect(a, b);
class XHarness extends Harness {
  String get hint => 'expect( fail( as dynamic';
  bool get failed => state.fail();
  Future<void> expectNothing() async {}
}
''';
      expect(scan('test/features/x/x_harness.dart', src), isEmpty);
      expect(
        scan('test/features/x/x_test.dart', 'f() => expect(1, 1);'),
        isEmpty,
      );
    });
  });
}
