// A key named on the screen must act where it is shown (otherwise, for example,
// «Пояснення (F8)» of «Реєстр ПН» does nothing). A button label, tooltip or
// hint gets its key from `AppCommands.withKey` (`key_texts_test.dart` covers
// texts with a key outside it), and the key it names must be bound in the same
// file:
//
// * an `AppAction` of the screen takes it (`shortcut: KEY`), and its
//   `ActionHost` runs it wherever the focus is within the host (F-keys and Ins
//   from a text field too);
// * a map of bindings (`KEY: …` of `CallbackShortcuts`), `KEY.accepts(…)`, or a
//   handler of its trigger (`LogicalKeyboardKey.<trigger>`);
// * Ctrl+Enter of a dialog is bound by its main button (`DialogPrimary`),
//   `onSubmit` or `EnterSubmits`; a plain Enter presses the button whose text
//   names it;
// * the keys of the shell and of the route: Esc closes a dialog and goes back
//   (`PageBackKeys`), F1 is the help, and the shell binds `ShellKeys` and the
//   keys of the panels.
//
// Text in a part of a form that names a key of the surrounding host («Спершу
// запишіть документ (Ctrl+S)») uses `withHostKey` instead: there a debug build
// checks that a host above takes the key. There are no per-file exceptions.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The trigger of each standard key of `AppCommands`: a file that handles
/// that trigger itself binds the key.
const _triggers = {
  'AppCommands.save': 'keyS',
  'AppCommands.print': 'keyP',
  'AppCommands.savePdf': 'keyP',
  'AppCommands.submit': 'enter',
  'AppCommands.submitAndStay': 'enter',
  'AppCommands.refresh': 'f5',
  'AppCommands.explain': 'f1',
  'AppCommands.create': 'insert',
  'AppCommands.open': 'f2',
  'AppCommands.copy': 'f9',
  'AppCommands.markDeletion': 'delete',
  'AppCommands.moveRowUp': 'arrowUp',
  'AppCommands.moveRowDown': 'arrowDown',
  'AppCommands.undo': 'keyZ',
  'AppCommands.redo': 'keyY',
};

/// The keys the shell and the routes bind for every screen.
final _global = RegExp(
  r'AppCommands\.back\b|DsDialog\.closeKey|LogicalKeyboardKey\.escape\b'
  r'|LogicalKeyboardKey\.f1\b|ShellKeys\.|BugReportScope\.activator'
  r'|\.activator\b|shownKey\b',
);

/// The positional arguments of the call whose `(` is at [open].
List<(int, int)> _positional(String code, int open) {
  // the closing bracket itself
  final end = closingOf(code, open);
  final close = code[end - 1] == ')' ? end - 1 : end;
  final out = <(int, int)>[];
  var depth = 0;
  var start = open + 1;
  for (var i = open + 1; i < close; i++) {
    final c = code[i];
    if ('([{'.contains(c)) depth++;
    if (')]}'.contains(c)) depth--;
    if (c == ',' && depth == 0) {
      out.add((start, i));
      start = i + 1;
    }
  }
  if (code.substring(start, close).trim().isNotEmpty) out.add((start, close));
  return out;
}

/// Whether [key] (the text of a key expression) is bound in [rest] — the
/// code of its file without the call that names it.
bool keyBound(String key, String rest) {
  if (key == 'null' || _global.hasMatch(key)) return true;
  final k = RegExp.escape(key);
  if (RegExp('shortcut:\\s*$k\\b').hasMatch(rest)) return true;
  if (RegExp('(?<![\\w.])$k\\s*:').hasMatch(rest)) return true;
  if (RegExp('$k\\s*\\.accepts\\(').hasMatch(rest)) return true;
  if (key == 'AppCommands.submit' &&
      RegExp(r'\b(primary|onSubmit):|EnterSubmits').hasMatch(rest)) {
    return true;
  }
  // A grid, a list under a field read Ins (its pair) themselves.
  if (key == 'AppCommands.create' && rest.contains('AppCommands.isCreate(')) {
    return true;
  }
  if (key == 'AppCommands.explain' &&
      RegExp(r'isExplain|AppCommands\.explain').hasMatch(rest)) {
    return true;
  }
  // The «?» of an explained value (`ExplainButton`, for the mouse) names
  // Shift+F1 of the value it is on; every component that adds it handles the
  // key (see the test below).
  if (key == 'AppCommands.explain' && rest.contains('class ExplainButton')) {
    return true;
  }
  // A plain Enter presses the button whose text names it.
  if (RegExp(r'^(const\s+)?SingleActivator\(\s*LogicalKeyboardKey\.enter\s*\)$')
      .hasMatch(key)) {
    return true;
  }
  final trigger =
      _triggers[key] ??
      RegExp(r'LogicalKeyboardKey\.(\w+)').firstMatch(key)?.group(1);
  if (trigger != null &&
      RegExp('LogicalKeyboardKey\\.$trigger\\b').hasMatch(rest)) {
    return true;
  }
  if (_triggers.containsKey(key)) return false;
  // A key with its own name is either passed into the file (a parameter, a
  // field of the action) or declared there and used by its handler.
  final name = RegExp(r'(\w+)\s*$').firstMatch(key)?.group(1);
  if (name == null) return false;
  if (RegExp('(?<![\\w])$name(?![\\w])').hasMatch(rest)) return true;
  // The key is declared in another file, whose handler binds its trigger.
  return _declaredBound[name] ?? false;
}

/// The keys declared as constants in a file of `lib/`
/// (`const helpCopySectionKey = PrimaryActivator(LogicalKeyboardKey.keyC, …)`),
/// and whether that file binds them, by name (`NAME:`, `NAME.accepts(`,
/// `shortcut: NAME`) or with a handler of their trigger.
final Map<String, bool> _declaredBound = () {
  final out = <String, bool>{};
  for (final (_, src) in libSources()) {
    final code = blankCommentsAndStrings(src);
    for (final m in RegExp(
      r'const\s+(\w+)\s*=\s*(?:Primary|Single)Activator\(\s*'
      r'LogicalKeyboardKey\.(\w+)',
    ).allMatches(code)) {
      final rest = code.substring(0, m.start) + code.substring(m.end);
      final name = RegExp.escape(m[1]!);
      out[m[1]!] =
          RegExp(
            '(?<![\\w.])$name\\s*:|$name\\s*\\.accepts\\(|shortcut:\\s*$name\\b',
          ).hasMatch(rest) ||
          RegExp('LogicalKeyboardKey\\.${m[2]}\\b').hasMatch(rest);
    }
  }
  return out;
}();

/// The `withKey` calls of [src] whose key is not bound in the file: line
/// and key.
List<(int, String)> unboundKeyLabels(String src) {
  final code = blankComments(src);
  final logic = blankCommentsAndStrings(src);
  final out = <(int, String)>[];
  for (final (at, open) in callsOf(logic, 'AppCommands.withKey')) {
    final args = _positional(logic, open);
    if (args.length < 3) continue;
    final key = code.substring(args[2].$1, args[2].$2).trim();
    final end = closingOf(logic, open);
    final rest =
        logic.substring(0, at) + ' ' * (end - at) + logic.substring(end);
    if (!keyBound(key, rest)) out.add((lineOf(src, at), key));
  }
  return out;
}

void main() {
  test('every key named by AppCommands.withKey is bound where it is shown', () {
    final unbound = [
      for (final (path, src) in libSources())
        for (final (line, key) in unboundKeyLabels(src)) '$path:$line: $key',
    ];
    expect(unbound, isEmpty);
  });

  test('every component that puts the «?» of an explained value takes '
      'Shift+F1 (AppCommands.isExplain)', () {
    final without = [
      for (final (path, src) in libSources())
        if (!path.endsWith('explain_mark.dart') &&
            RegExp(r'(?<![\w.])ExplainButton\s*\.\s*\w+\s*\(')
                .hasMatch(blankCommentsAndStrings(src)) &&
            !src.contains('isExplain'))
          path,
    ];
    expect(without, isEmpty);
  });

  group('the scanner', () {
    test('a key of an action, of a map, of a handler is bound', () {
      const src = '''
Widget a(BuildContext c) => ActionHost(actions: [
  AppAction(id: 'x', label: l, shortcut: AppCommands.save, run: r),
], child: Text(AppCommands.withKey(c, 'Записати', AppCommands.save)));
Widget b(BuildContext c) => CallbackShortcuts(
  bindings: {_toggleKey: t},
  child: Text(AppCommands.withKey(c, 'Панель', _toggleKey)),
);
Widget d(BuildContext c) => Focus(
  onKeyEvent: (n, e) => e.logicalKey == LogicalKeyboardKey.arrowUp ? h : i,
  child: Text(AppCommands.withKey(c, 'Вище', AppCommands.moveRowUp)),
);
''';
      expect(unboundKeyLabels(src), isEmpty);
    });

    test('a standard key nothing in the file binds is found', () {
      const src = '''
Widget a(BuildContext c) => Text(
  AppCommands.withKey(c, 'Друк', AppCommands.print),
);
Widget b(BuildContext c) => Text(
  AppCommands.withKey(c, 'Додати', AppCommands.create),
);
''';
      expect(
        [for (final (_, key) in unboundKeyLabels(src)) key],
        ['AppCommands.print', 'AppCommands.create'],
      );
    });

    test(
      'Ctrl+Enter of a dialog with its main button is bound; Esc always',
      () {
        const src = '''
Widget a(BuildContext c) => AppDialog(
  primary: DialogPrimary.button(onPressed: f, label: Text(
    AppCommands.withKey(c, 'Записати', AppCommands.submit),
  )),
  closeButton: Text(AppCommands.withKey(c, 'Закрити', DsDialog.closeKey)),
);
''';
        expect(unboundKeyLabels(src), isEmpty);
      },
    );
  });
}
