// Ctrl+Enter confirms every dialog except a dangerous one. The main button of
// `AppDialog` and `AppCard` is a `DialogPrimary`, a closed set that the
// compiler enforces: the dialog builds the button from it and binds its
// Ctrl+Enter, so a main button whose action no key knows cannot be written.
// What the type cannot see is guarded here, with no exceptions:
//
// * a button that looks like a main one (`FilledButton`, `BusyButton`, a filled
//   `DangerButton`) put among the `actions:` of a dialog, outside
//   `DialogPrimary`, so no key presses it;
// * an `onSubmit:` beside a `primary:`, which is a second Ctrl+Enter that would
//   differ from the button (the dialog asserts it too).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The dialogs whose main button is a `DialogPrimary`.
const _scaffolds = ['AppDialog', 'AppCard'];

/// The buttons that look like the main one of a place.
final _mainButton = RegExp(
  r'(?<![\w.])(FilledButton(\.icon|\.tonal)?|BusyButton|DangerButton)\s*\(',
);

List<Violation> dialogSubmitViolations(String path, String src) {
  final code = blankCommentsAndStrings(src);
  final out = <Violation>[];
  for (final name in _scaffolds) {
    for (final (at, open) in callsOf(code, name)) {
      final args = namedArgsAt(code, open);
      if (args.containsKey('primary') && args.containsKey('onSubmit')) {
        out.add(
          Violation(
            path,
            lineOf(src, at),
            '$name: onSubmit beside primary — Ctrl+Enter of a dialog with '
            'a main button is that button (DialogPrimary)',
          ),
        );
      }
      if (args['actions'] case final actions?) {
        for (final m in _mainButton.allMatches(actions.value)) {
          out.add(
            Violation(
              path,
              lineOf(src, actions.start + m.start),
              '$name: ${m[1]} among actions — the main button of a dialog '
              'is its primary (DialogPrimary), which Ctrl+Enter presses',
            ),
          );
        }
      }
    }
  }
  return out;
}

void main() {
  test('every main button of a dialog is its DialogPrimary: none among the '
      'actions, no second Ctrl+Enter', () {
    final violations = [
      for (final (path, source) in libSources())
        ...dialogSubmitViolations(path, source),
    ];
    expect(violations.map((v) => '$v'), isEmpty);
  });

  group('the scanner', () {
    List<String> scan(String src) => dialogSubmitViolations(
      'lib/x.dart',
      src,
    ).map((v) => v.message).toList();

    test('a filled button among the actions is found, a text one is not', () {
      const src = '''
Widget a() => AppDialog(
  title: 'x',
  actions: [
    TextButton(onPressed: f, child: Text('Інше')),
    FilledButton(onPressed: g, child: Text('Записати')),
  ],
  primary: DialogPrimary.button(onPressed: h, label: Text('OK')),
  child: c,
);
Widget b() => AppCard(
  title: 'x',
  onClose: f,
  actions: [BusyButton(busy: false, onPressed: g, icon: i, label: l)],
  child: c,
);
''';
      final found = scan(src);
      expect(found, hasLength(2));
      expect(found.first, contains('FilledButton among actions'));
      expect(found.last, contains('BusyButton among actions'));
    });

    test('onSubmit beside primary is found; alone it is not', () {
      const src = '''
Widget a() => AppDialog(
  title: 'x',
  onSubmit: f,
  primary: DialogPrimary.button(onPressed: f, label: Text('OK')),
  child: c,
);
Widget b() => AppDialog(title: 'x', onSubmit: f, child: c);
''';
      expect(scan(src), [contains('onSubmit beside primary')]);
    });

    test('a button named in a comment or a string is not a button', () {
      const src = '''
Widget a() => AppDialog(
  title: 'FilledButton(',
  // FilledButton( in actions
  actions: [OutlinedButton(onPressed: f, child: Text('FilledButton('))],
  child: c,
);
''';
      expect(scan(src), isEmpty);
    });
  });
}
