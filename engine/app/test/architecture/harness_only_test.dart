import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';

/// Tests talk to the UI only through harnesses: no raw `find.`, no `tester.`
/// actions or widget reads, no finder matchers in a `*_test.dart`. Allowed:
/// `tester.pumpWidget`, `tester.pump*`, `tester.view`, `tester.binding`,
/// `tester.runAsync`. There are no per-file exceptions: whatever a test needs
/// becomes a harness method. Only the tests of the harness core
/// (`test/harness_core/`) use the raw API.
void main() {
  test('tests use harnesses, not the raw tester and finders', () {
    final violations = [
      for (final (path, source) in dartSources('test'))
        ...harnessOnlyViolations(path, source),
    ];
    expect(violations.map((v) => '$v'), isEmpty);
  });

  group('the scanner', () {
    List<String> scan(String path, String src) =>
        harnessOnlyViolations(path, src).map((v) => v.message).toList();

    test('finds raw calls and matchers', () {
      const src = '''
void main() {
  testWidgets('x', (tester) async {
    await tester.tap(find.text('a'));
    await tester.enterText(f, 'b');
    tester.widget<Text>(f);
    final g = await tester.createGesture();
    await tester.drag(f, Offset.zero);
    expect(f, findsOneWidget);
  });
}
''';
      final found = scan('test/features/x/x_test.dart', src);
      expect(found, hasLength(7));
      expect(found.where((m) => m.startsWith('raw find.')), hasLength(1));
      expect(found.where((m) => m.startsWith('finder matcher')), hasLength(1));
    });

    test('skips comments, strings, harness methods and allowed calls', () {
      const src = '''
// await tester.tap(find.text('a'));
/* expect(f, findsNothing); */
void main() {
  testWidgets('tester.tap and find.text in a name', (tester) async {
    await tester.pumpWidget(app);
    await tester.pumpAndSettle();
    tester.view.physicalSize = size;
    await form.tap();
    await table.find.call();
    expect(form.saveButton.exists, isTrue);
  });
}
''';
      expect(scan('test/features/x/x_test.dart', src), isEmpty);
    });

    test('looks only at tests outside the harness core', () {
      const src = 'f() => tester.tap(find.text("a"));';
      expect(scan('test/features/x/x_harness.dart', src), isEmpty);
      expect(scan('test/harness_core/harness_core_test.dart', src), isEmpty);
      expect(scan('lib/x.dart', src), isEmpty);
      expect(scan('test/core/x_test.dart', src), hasLength(2));
    });
  });
}
