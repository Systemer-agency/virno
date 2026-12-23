// An error becomes text for a user only through `describeError`
// (core/ui/error_view): it shows the text of an error only when that text is
// Ukrainian, and «Неочікувана помилка програми …» instead of «Bad state: …»,
// «RpcException(1004): …» or the platform's bare «Error». So no string under
// `lib/` interpolates an error object itself (`'$e'`, `'${error}'`,
// `e.toString()`): a caught one (`catch (e)`, `catchError((e) …)`), the error
// of an `AsyncValue` (`AsyncError(:final error)`, `error: (e, _) =>`), a
// parameter, a field or a getter of the type `Object` named as an error
// (`Object? _loadError`), or `error` reached through another object
// (`${state.error}`, `widget.error`). The error itself goes only into the
// diagnostics of a bug report (`recordError`) and the console (`debugPrint`).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// Files that deliberately hold the error itself: the diagnostics of a bug
/// report, `describeError` and its record of what it hid, and the transport,
/// whose `RpcException.data` is the raw detail for the diagnostics (its
/// messages are written in Ukrainian).
const _exemptFiles = <String>[
  'lib/core/diagnostics/',
  'lib/core/ui/error_view/error_view.dart',
  'lib/core/rpc/',
];

/// Calls whose arguments may carry the error itself: the diagnostics, the
/// console and a rethrown error (its text goes through `describeError` again
/// when it reaches a user).
const _exemptCalls = <String>[
  'recordError',
  'debugPrint',
  'print',
  'log',
  'Exception',
  'StateError',
  'ArgumentError',
  'UnsupportedError',
  'FlutterError',
  'assert',
];

final _bindings = <RegExp>[
  RegExp(r'\bcatch\s*\(\s*(\w+)'),
  RegExp(r'\bcatchError\s*\(\s*\(\s*(?:Object\??\s+)?(\w+)'),
  RegExp(r'\bAsyncError\s*\(\s*:\s*final\s+(\w+)'),
  RegExp(r'\bAsyncError\s*\(\s*error\s*:\s*final\s+(\w+)'),
  RegExp(r'\b(?:error|onError)\s*:\s*\(\s*(?:Object\??\s+)?(\w+)\s*[,)]'),
  // Matches a parameter, a variable or a field that holds an error, and a
  // getter of one (`Object? _loadError;`, `Object? get actionError`).
  RegExp(
    r'\b(?:Object|Exception|Error)\??\s+'
    r'(e|err|\w*(?:[eE]rror|[eE]xception))\s*[,);=]',
  ),
  RegExp(
    r'\b(?:Object|Exception|Error)\??\s+get\s+'
    r'(\w*(?:[eE]rror|[eE]xception))\b',
  ),
];

/// Names bound to an error anywhere in [code] (comments and strings
/// blanked).
Set<String> _errorNames(String code) => {
  for (final re in _bindings)
    for (final m in re.allMatches(code))
      if (m.group(1) != '_') m.group(1)!,
};

/// Ranges of the argument lists of [_exemptCalls] in [code].
List<(int, int)> _exemptRanges(String code) {
  final re = RegExp('\\b(?:${_exemptCalls.join('|')})\\s*\\(');
  return [
    for (final m in re.allMatches(code))
      (m.end - 1, closingOf(code, m.end - 1)),
  ];
}

List<Violation> _violations(String path, String src) {
  if (_exemptFiles.any(path.startsWith)) return const [];
  final code = blankCommentsAndStrings(src);
  final names = _errorNames(code);
  final exempt = _exemptRanges(code);
  bool exempted(int at) => exempt.any((r) => at > r.$1 && at < r.$2);
  // Reached through another object, `error` is one even where this file
  // binds no such name: `${state.error}` of an `AsyncValue`,
  // `widget.error`.
  final qualified = {...names, 'error'}.map(RegExp.escape).join('|');
  final bare = names.map(RegExp.escape).join('|');
  final interpolated = RegExp(
    '\\\$\\{\\s*[\\w.]+\\.($qualified)\\s*(?:\\.toString\\(\\)\\s*)?\\}'
    // `'$e.'` interpolates `e` too: a dot after the name is text
    '${names.isEmpty ? '' : '|\\\$($bare)\\b'
              '|\\\$\\{\\s*($bare)\\s*(?:\\.toString\\(\\)\\s*)?\\}'}',
  );
  final toText = RegExp(
    '(?<![\\w.])(?:\\w+\\.)+($qualified)\\s*\\.\\s*toString\\s*\\(\\s*\\)'
    '${names.isEmpty ? '' : '|(?<![\\w.])($bare)'
              '\\s*\\.\\s*toString\\s*\\(\\s*\\)'}',
  );
  final found = <Violation>[];
  for (final lit in stringLiterals(src)) {
    for (final m in interpolated.allMatches(lit.value)) {
      final at = lit.start + m.start;
      if (exempted(at)) continue;
      found.add(
        Violation(
          path,
          lineOf(src, at),
          'помилка «${m.group(1) ?? m.group(2) ?? m.group(3)}» вставлена в '
          'текст як є: '
          'для людини — describeError(…) (або showErrorSnack, ErrorPanel, '
          'ErrorBanner), сама помилка — лише в recordError',
        ),
      );
    }
  }
  for (final m in toText.allMatches(code)) {
    if (exempted(m.start)) continue;
    found.add(
      Violation(
        path,
        lineOf(code, m.start),
        'помилка «${m.group(1) ?? m.group(2)}».toString() стає текстом: для '
        'людини — '
        'describeError(…), сама помилка — лише в recordError',
      ),
    );
  }
  return found;
}

void main() {
  test('no string under lib/ shows an error object itself', () {
    final found = [
      for (final (path, src) in libSources()) ..._violations(path, src),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  group('the scanner', () {
    List<Violation> scan(String src) => _violations('lib/x.dart', src);

    test('a caught error in a text is found, through describeError it '
        'passes', () {
      expect(
        scan(r"""
void f() {
  try {} on Object catch (e) {
    show('Не вдалося: $e');
    show('Не вдалося: ${e}');
    show(e.toString());
  }
}
"""),
        hasLength(3),
      );
      expect(
        scan(r"""
void f() {
  try {} on Object catch (e) {
    show('Не вдалося: ${describeError(e)}');
    show('${e.message}');
  }
}
"""),
        isEmpty,
      );
    });

    test('the error of an AsyncValue and a parameter Object error are '
        'found', () {
      expect(
        scan(r"""
Widget a(AsyncValue v) => switch (v) {
  AsyncError(:final error) => Text('$error'),
  _ => const SizedBox(),
};
Widget b(AsyncValue v) => v.when(error: (err, _) => Text('$err'));
void c(Object error) => show(error.toString());
void d(Future f) => f.catchError((Object x) => show('$x'));
"""),
        hasLength(4),
      );
    });

    test('a field or a getter that holds an error, also reached through '
        'another object, and a sentence that ends after it are found', () {
      expect(
        scan(r"""
class S {
  Object? _loadError;
  Object? get actionError => null;
  Widget a() => Text('$_loadError');
  Widget b() => Text('Не вдалося: ${widget.actionError}');
  Widget c() => Text(editor.actionError.toString());
  Widget d() => Text('Не вдалося: $_loadError.');
  Widget e() => Text(describeError(_loadError!));
}
"""),
        hasLength(4),
      );
    });

    test('the error of an AsyncValue reached as a property is found in a '
        'file that binds no error', () {
      expect(
        scan(r"""
Widget a(AsyncValue v) => Text('${v.error}');
Widget b(AsyncValue v) => Text(v.error.toString());
Widget c(Fill f) => Text(f.message);
"""),
        hasLength(2),
      );
    });

    test('the diagnostics, the console and comments may carry the error', () {
      expect(
        scan(r"""
void f() {
  try {} on Object catch (e, st) {
    ClientDiagnostics.instance.recordError('x', '$e', stack: '$st');
    debugPrint('failed: $e');
    // show('$e') — a comment
    throw StateError('wrapped: $e');
  }
}
"""),
        isEmpty,
      );
    });
  });
}
