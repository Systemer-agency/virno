// One startup of the client: `runOblik`, the widget tests (`pumpApp`) and the
// tests on a real build (`pumpLiveApp`) build the app in the same scope of
// providers, `clientApp` of `lib/bootstrap.dart`, with `startOverrides`. A
// provider set only in `runOblik` would slip past the tests; this guard rules
// that out:
//
// * the app (`OblikApp()`) is built only by `clientApp`;
// * `pumpApp` and `pumpLiveApp` build it through `clientApp`;
// * `runOblik` adds to `clientApp` only its environment (the storage and the
//   local server), which a test replaces with its own.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';
import 'source_scanner.dart';

/// The providers that `runOblik` sets outside `startOverrides`: the startup
/// environment. Every other provider goes into `startOverrides`.
const _environment = {
  'keyValueStoreProvider',
  'artifactStoreProvider',
  'localBackendProvider',
};

/// `<name>Provider.overrideWith…(` of [src].
Iterable<(String, int)> overridesIn(String src) sync* {
  for (final m in RegExp(
    r'\b(\w+Provider)\s*\.\s*overrideWith',
  ).allMatches(src)) {
    yield (m[1]!, m.start);
  }
}

/// The text of the function [name] of [src]: from its name to the end of
/// its body (`=> …;` or `{ … }`).
(int, int)? functionIn(String src, String name) {
  // A top-level declaration: its type starts the line (a call of it is
  // indented or follows something else).
  final head = RegExp(
    '(^|\\n)[A-Za-z_][\\w<>, ?]*\\s${RegExp.escape(name)}\\s*\\(',
  ).firstMatch(src);
  if (head == null) return null;
  final params = closingOf(src, head.end - 1);
  final arrow = src.indexOf('=>', params);
  final brace = src.indexOf('{', params);
  if (arrow >= 0 && (brace < 0 || arrow < brace)) {
    return (head.start, src.indexOf(';\n', arrow) + 1);
  }
  return (head.start, closingOf(src, brace));
}

void main() {
  final bootstrap = blankCommentsAndStrings(
    File('lib/bootstrap.dart').readAsStringSync(),
  );

  test('the app is built only by clientApp', () {
    final found = <String>[];
    for (final top in ['lib', 'test', 'integration_test']) {
      for (final (path, src) in dartSources(top)) {
        final code = blankCommentsAndStrings(src);
        for (final (at, _) in callsOf(code, 'OblikApp')) {
          // The constructor of the widget itself.
          if (path == 'lib/app.dart' &&
              RegExp(r'const\s+$').hasMatch(code.substring(0, at)) &&
              code.substring(at).startsWith('OblikApp({super.key})')) {
            continue;
          }
          if (path == 'lib/bootstrap.dart') {
            final span = functionIn(code, 'clientApp');
            if (span != null && at > span.$1 && at < span.$2) continue;
          }
          found.add('$path:${lineOf(code, at)}');
        }
      }
    }
    expect(
      found,
      isEmpty,
      reason:
          'build the client with clientApp (lib/bootstrap.dart): its scope '
          'is the one runOblik starts',
    );
  });

  test('pumpApp and pumpLiveApp start through clientApp', () {
    for (final path in [
      'test/support/test_app.dart',
      'integration_test/support/live_app.dart',
    ]) {
      final code = blankCommentsAndStrings(File(path).readAsStringSync());
      expect(callsOf(code, 'clientApp'), isNotEmpty, reason: path);
      expect(callsOf(code, 'ProviderScope'), isEmpty, reason: path);
    }
  });

  test('runOblik adds to clientApp only the environment of the start', () {
    final start = functionIn(bootstrap, 'startOverrides')!;
    final outside = [
      for (final (name, at) in overridesIn(bootstrap))
        if (!(at > start.$1 && at < start.$2) && !_environment.contains(name))
          '$name (line ${lineOf(bootstrap, at)})',
    ];
    expect(
      outside,
      isEmpty,
      reason:
          'a provider every start needs goes into startOverrides '
          '(lib/bootstrap.dart), so the tests have it too',
    );
    expect(callsOf(bootstrap, 'ProviderScope'), hasLength(1));
  });

  group('the scanner', () {
    const src = '''
Widget clientApp({required List<int> modules}) => ProviderScope(
  overrides: [a.overrideWithValue(1)],
  child: const OblikApp(),
);

List<Override> startOverrides(List<int> modules) {
  return [catalogProvider.overrideWithValue(x)];
}

void _start() {
  runApp(clientApp(modules: m, overrides: [
    keyValueStoreProvider.overrideWithValue(s),
    rpcProvider.overrideWithValue(r),
  ]));
}
''';

    test('finds a function with an arrow and with a body', () {
      final arrow = functionIn(src, 'clientApp')!;
      expect(src.substring(arrow.$1, arrow.$2), contains('OblikApp'));
      expect(src.substring(arrow.$1, arrow.$2), isNot(contains('startOver')));
      final body = functionIn(src, 'startOverrides')!;
      expect(src.substring(body.$1, body.$2), contains('catalogProvider'));
      expect(src.substring(body.$1, body.$2), isNot(contains('_start')));
    });

    test('finds the overrides by provider', () {
      expect(
        [for (final (n, _) in overridesIn(src)) n],
        ['catalogProvider', 'keyValueStoreProvider', 'rpcProvider'],
      );
    });
  });
}
