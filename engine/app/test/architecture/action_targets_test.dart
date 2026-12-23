// Every action with a key has a target that a finger can reach: on a phone or a
// tablet without a keyboard, «Відкрити» (F2) or «Скопіювати» (F9) of a journal
// must be a button or a menu entry.
//
// An `ActionHost` draws its actions with `ActionButtons`. Without `only:` it
// draws all of them. With `only:` it leaves the rest out, and then the same
// screen draws «⋮» (`ActionMoreButton`), which holds every action of the host
// that no button draws (`ActionHostState.withoutTarget`; the screen's own
// button counts through `ActionTarget`). The rule: a library (a file with its
// `part`s) that writes `ActionButtons(only: …)` writes an `ActionMoreButton`
// too. At run time, the same means that `ActionHostHarness.keyedWithoutTarget`
// is empty (the tests of the journal, `ListBuilder` and «⋮»).
//
// The screens of other zones that still lack «⋮» are listed in [_waiting] with
// their zone. The list only shrinks: a listed file that follows the rule fails
// the test until its line is removed.
import 'package:flutter_test/flutter_test.dart';

import 'a4_rules.dart';
import 'source_scanner.dart';

/// The libraries (paths from `engine/app/`) that still write
/// `ActionButtons(only: …)` without «⋮», with the zone that adds it. It is up
/// to that zone to check whether each of them hides a command with a key at
/// all: «⋮» draws nothing when every action has a button.
const _waiting = <String, String>{
  // The list of databases of the login screen and «Ця база» with its backups.
  'lib/features/bases/base_page/base_page.dart': 'поза хвилею',
  'lib/features/bases/bases_manager/bases_manager.dart': 'поза хвилею',
  'lib/features/bases/server_journal_dialog/server_journal_dialog.dart':
      'поза хвилею',
  'lib/features/catalogs/catalog_item_dialog/catalog_item_dialog.dart':
      'поза хвилею',
  'lib/features/catalogs/catalog_item_page/catalog_item_page.dart':
      'поза хвилею',
  'lib/features/history/audit_journal_page/audit_journal_page.dart':
      'поза хвилею',
  'lib/features/migration/migration_page/migration_page.dart': 'поза хвилею',
  'lib/features/migration/migration_page/migration_steps.dart': 'поза хвилею',
  'lib/features/sections/processor_page/processor_page.dart': 'поза хвилею',
};

/// The libraries of `lib/`: the path of a library and its source with the
/// sources of its parts (comments and strings blanked).
Map<String, String> _libraries() {
  final sources = {
    for (final (path, src) in dartSources('lib'))
      path: blankCommentsAndStrings(src),
  };
  final raw = {for (final (path, src) in dartSources('lib')) path: src};
  final partOf = RegExp(r'''^part of\s+['"]([^'"]+)['"]''', multiLine: true);
  final libraries = <String, StringBuffer>{};
  for (final MapEntry(key: path, value: src) in raw.entries) {
    final m = partOf.firstMatch(src);
    final owner = m == null
        ? path
        : Uri.parse(path).resolve(m.group(1)!).toString();
    (libraries[owner] ??= StringBuffer()).writeln(sources[path]);
  }
  return {for (final e in libraries.entries) e.key: e.value.toString()};
}

/// The libraries that hide actions behind `only:` without «⋮».
List<String> actionsWithoutTarget(Map<String, String> libraries) => [
  for (final MapEntry(key: path, value: src) in libraries.entries)
    if (_hidesActions(src) && callsOf(src, 'ActionMoreButton').isEmpty) path,
]..sort();

bool _hidesActions(String src) => callsOf(
  src,
  'ActionButtons',
).any((call) => namedArgsAt(src, call.$2).containsKey('only'));

void main() {
  test('every ActionButtons(only: …) has «⋮» on its screen', () {
    final found = actionsWithoutTarget(_libraries());
    final fresh = [
      for (final p in found)
        if (!_waiting.containsKey(p)) p,
    ];
    expect(
      fresh,
      isEmpty,
      reason:
          'ActionButtons(only: …) leaves actions out: add ActionMoreButton() '
          'beside them (and ActionTarget around a button of your own), so a '
          'command with a key has a target a finger reaches',
    );
    final kept = [
      for (final p in _waiting.keys)
        if (!found.contains(p)) p,
    ];
    expect(
      kept,
      isEmpty,
      reason: 'these keep the rule now: remove them from _waiting',
    );
  });

  group('the scanner', () {
    test('only: without ActionMoreButton is found, parts count', () {
      final libs = {
        'lib/a.dart': "ActionButtons(only: ['post']);",
        'lib/b.dart': "ActionButtons(only: ['post']); ActionMoreButton();",
        'lib/c.dart': 'ActionButtons();',
      };
      expect(actionsWithoutTarget(libs), ['lib/a.dart']);
    });
  });
}
