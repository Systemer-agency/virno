// The A4 rules of the widget tests: tests talk to the UI only through
// harnesses, harnesses hold no checks, and every component has a harness and a
// mirrored test folder. These are pure functions over (path, source), so each
// guard checks both the real tree and its own scanner.
//
// The self-check script of the refactoring mirrors the same rules; keep both in
// step.
import 'dart:io';

import 'source_scanner.dart';

/// Raw `tester.` actions and reads a test must leave to a harness.
final testerAction = RegExp(
  r'(?<![\w.])tester\s*\.\s*(tap\w*|enterText|sendKeyEvent|sendKeyDownEvent|'
  r'sendKeyUpEvent|sendKeyRepeatEvent|widget\s*[<(]|widgetList|state\s*<|'
  r'element\s*\(|getSize|getRect|getCenter|getTopLeft|getTopRight|'
  r'getBottomLeft|getBottomRight|longPress\w*|\w*[dD]rag\w*|fling\w*|'
  r'createGesture|startGesture)',
);

/// A raw finder.
final rawFind = RegExp(r'(?<![\w.])find\s*\.');

/// The finder matchers (a harness answers «is it there» with a value).
final finderMatcher = RegExp(
  r'\bfinds(OneWidget|Nothing|Widgets|NWidgets|AtLeastNWidgets)\b',
);

/// A check in a harness.
final check = RegExp(
  r'(?<![\w.])(expect|expectLater|fail|markTestSkipped)\s*\(',
);

/// A read of a private type: `as dynamic`, a `runtimeType` comparison.
final dynamicRead = RegExp(
  r"\bas\s+dynamic\b|runtimeType(\s*\.\s*toString\s*\(\s*\))?\s*\}?\s*'?\s*==",
);

/// Whether [path] (relative to `engine/app/`, with `/`) is a harness file.
bool isHarnessFile(String path) =>
    path.endsWith('_harness.dart') ||
    (path.startsWith('test/harness_core/') && !path.endsWith('_test.dart'));

/// Whether [path] is a test that must talk to the UI through harnesses.
/// The tests of the harness core itself (`test/harness_core/`) are the only
/// place where the raw API is exercised.
bool isHarnessOnlyTest(String path) =>
    path.startsWith('test/') &&
    path.endsWith('_test.dart') &&
    !path.startsWith('test/harness_core/');

/// harness_only: raw `tester.`/`find.` calls and finder matchers in a test.
List<Violation> harnessOnlyViolations(String path, String source) {
  if (!isHarnessOnlyTest(path)) return const [];
  final code = blankCommentsAndStrings(source);
  return [
    for (final (rx, what) in [
      (testerAction, 'raw tester action/read'),
      (rawFind, 'raw find.'),
      (finderMatcher, 'finder matcher'),
    ])
      for (final m in rx.allMatches(code))
        Violation(path, lineOf(code, m.start), '$what: ${m[0]}'),
  ];
}

/// harness_purity: checks and private-type reads in a harness.
List<Violation> harnessPurityViolations(String path, String source) {
  if (!isHarnessFile(path)) return const [];
  final code = blankCommentsAndStrings(source);
  return [
    for (final m in check.allMatches(code))
      Violation(path, lineOf(code, m.start), '${m[1]}( in a harness'),
    for (final m in dynamicRead.allMatches(code))
      Violation(path, lineOf(code, m.start), 'dynamic/runtimeType read'),
  ];
}

/// Public widget classes declared in [source].
final widgetClass = RegExp(
  r'^class\s+([A-Z]\w*)(?:<[^>{]*>)?\s+extends\s+(?:StatelessWidget|'
  r'StatefulWidget|ConsumerWidget|ConsumerStatefulWidget|HookWidget|'
  r'HookConsumerWidget|InheritedWidget|InheritedNotifier\b[^{]*)\b',
  multiLine: true,
);

/// Harness classes declared in [source].
final harnessClass = RegExp(
  r'^\s*(?:abstract\s+|final\s+|base\s+)*class\s+(\w+Harness)\b',
  multiLine: true,
);

Iterable<String> widgetClassesIn(String source) =>
    widgetClass.allMatches(blankCommentsAndStrings(source)).map((m) => m[1]!);

Iterable<String> harnessClassesIn(String source) =>
    harnessClass.allMatches(blankCommentsAndStrings(source)).map((m) => m[1]!);

/// The roots whose component folders are mirrored in `test/`.
const componentRoots = ['lib/core/ui', 'lib/shell', 'lib/features'];

/// Whether a widget class of [path] needs a harness: every public widget
/// of `lib/core/ui` and `lib/shell`, the pages and dialogs of features.
bool needsHarness(String path, String widget) =>
    !path.startsWith('lib/features/') ||
    RegExp(r'(Page|Dialog)$').hasMatch(widget);

/// Component folders (a folder `D` holding `D.dart`) given the list of
/// files under the component roots.
Iterable<String> componentFolders(Iterable<String> libFiles) sync* {
  for (final f in libFiles) {
    final parts = f.split('/');
    if (parts.length < 2) continue;
    final dir = parts.sublist(0, parts.length - 1).join('/');
    if (parts.last == '${parts[parts.length - 2]}.dart' &&
        componentRoots.any((r) => dir == r || dir.startsWith('$r/'))) {
      yield dir;
    }
  }
}

/// The mirror files a component folder [dir] needs in `test/`.
List<String> mirrorFiles(String dir) {
  final name = dir.split('/').last;
  final mirror = 'test/${dir.substring('lib/'.length)}';
  return ['$mirror/${name}_harness.dart', '$mirror/${name}_test.dart'];
}

/// Every Dart file under [top] as (path relative to `engine/app/`, source).
Iterable<(String, String)> dartSources(String top) sync* {
  for (final f in Directory(top).listSync(recursive: true).whereType<File>()) {
    if (!f.path.endsWith('.dart')) continue;
    yield (f.path.replaceAll(r'\', '/'), f.readAsStringSync());
  }
}
