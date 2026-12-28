// The table of the keys the program takes (`ShellKeys.taken`) holds every chord
// with Ctrl, Alt or ⌘ that a screen of `lib/` binds. Startup rejects a module's
// dock or action with such a key (`ShellContributions.of`), so a new key of a
// screen must enter the table together with the screen; otherwise a module's
// key would silently do nothing on that screen.
//
// The key of a dock or an action that a module of this program adds to the
// shell is the other side of that rule: startup requires that the table does
// not have it, so it is not looked for there.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show SingleActivator;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/app_shell/shell_keys.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';

import 'a4_rules.dart';
import 'source_scanner.dart';

/// A literal chord of the source: the name of its `LogicalKeyboardKey` and
/// its modifiers, as in `SingleActivator(LogicalKeyboardKey.keyD, control:
/// true, shift: true)`.
typedef Chord = ({String key, bool control, bool shift, bool alt, bool meta});

/// The literal chords in [src] with Ctrl, Alt or ⌘ (a key named in code,
/// `AppCommands.save.trigger`, is not read: such keys are added to the table by
/// hand).
///
/// A `PrimaryActivator(LogicalKeyboardKey.keyS)` (Ctrl+S, ⌘S on a Mac) is read
/// as its Ctrl chord: the table lists the keys as Linux and Windows have them.
Iterable<(Chord, int)> chordsIn(String src) sync* {
  final calls = [
    for (final (_, open) in callsOf(src, 'SingleActivator')) (open, false),
    for (final (_, open) in callsOf(src, 'PrimaryActivator')) (open, true),
  ];
  for (final (open, primary) in calls) {
    final close = closingOf(src, open);
    // `closingOf` gives the offset of the closing bracket itself.
    final args = src.substring(open + 1, close);
    final key = RegExp(r'^\s*LogicalKeyboardKey\.(\w+)\s*(,|$)')
        .firstMatch(args);
    if (key == null) continue;
    bool flag(String name) => RegExp('\\b$name\\s*:\\s*true\\b').hasMatch(args);
    final chord = (
      key: key[1]!,
      control: primary || flag('control'),
      shift: flag('shift'),
      alt: flag('alt'),
      meta: flag('meta'),
    );
    if (chord.control || chord.alt || chord.meta) yield (chord, open);
  }
}

/// The `LogicalKeyboardKey` named [name] (`keyD`, `arrowLeft`, `f5`,
/// `digit0`, `numpadEnter`) by its debug name («Key D», «Arrow Left»,
/// «F5», «Digit 0», «Numpad Enter»).
LogicalKeyboardKey? keyNamed(String name) {
  final words = name
      .replaceAllMapped(RegExp('([a-z])([A-Z0-9])'), (m) => '${m[1]} ${m[2]}')
      .split(' ');
  final spaced = [for (final w in words) w[0].toUpperCase() + w.substring(1)]
      .join(' ');
  // A function key is «F5», not «F 5».
  final candidates = {spaced, spaced.replaceFirst(RegExp(r'^F (?=\d+$)'), 'F')};
  for (final k in LogicalKeyboardKey.knownLogicalKeys) {
    if (candidates.contains(k.debugName)) return k;
  }
  return null;
}

void main() {
  test('every chord with Ctrl, Alt or ⌘ of lib/ is in ShellKeys.taken', () {
    final shell = ShellContributions.of(ActiveModules(clientModules));
    final ofModules = [
      for (final d in shell.docks) ...[
        d.activator,
        for (final k in d.keys) k.activator,
      ],
      for (final a in shell.actions) ?a.activator,
    ];
    final missing = <String>[];
    for (final (path, src) in dartSources('lib')) {
      final code = blankCommentsAndStrings(src);
      for (final (chord, at) in chordsIn(code)) {
        final key = keyNamed(chord.key);
        if (key == null) {
          missing.add('$path:${lineOf(code, at)}: no key «${chord.key}»');
          continue;
        }
        final activator = SingleActivator(
          key,
          control: chord.control,
          shift: chord.shift,
          alt: chord.alt,
          meta: chord.meta,
        );
        if (ofModules.any((k) => ShellKeys.same(k, activator))) continue;
        if (!ShellKeys.isTaken(activator)) {
          missing.add('$path:${lineOf(code, at)}: $chord');
        }
      }
    }
    expect(
      missing,
      isEmpty,
      reason: 'add the key to ShellKeys.taken (lib/shell/app_shell/shell_keys.dart)',
    );
  });

  group('the scanner', () {
    test('reads the literal chords with their modifiers', () {
      const src = '''
const a = SingleActivator(LogicalKeyboardKey.keyD, control: true, shift: true);
const b = SingleActivator(
  LogicalKeyboardKey.f5,
  control: true,
);
const c = SingleActivator(LogicalKeyboardKey.escape);
final d = SingleActivator(AppCommands.save.trigger, control: true);
const e = SingleActivator(LogicalKeyboardKey.digit0, alt: true);
const f = PrimaryActivator(LogicalKeyboardKey.keyS, shift: true);
''';
      expect(
        [for (final (c, _) in chordsIn(src)) c.key],
        ['keyD', 'f5', 'digit0', 'keyS'],
      );
      expect(chordsIn(src).first.$1.shift, isTrue);
      final primary = chordsIn(src).last.$1;
      expect(primary.control && primary.shift && !primary.meta, isTrue);
    });

    test('finds the keys by their names', () {
      expect(keyNamed('keyD'), LogicalKeyboardKey.keyD);
      expect(keyNamed('arrowLeft'), LogicalKeyboardKey.arrowLeft);
      expect(keyNamed('f5'), LogicalKeyboardKey.f5);
      expect(keyNamed('f12'), LogicalKeyboardKey.f12);
      expect(keyNamed('digit0'), LogicalKeyboardKey.digit0);
      expect(keyNamed('numpadEnter'), LogicalKeyboardKey.numpadEnter);
      expect(keyNamed('pageDown'), LogicalKeyboardKey.pageDown);
      expect(keyNamed('backspace'), LogicalKeyboardKey.backspace);
    });
  });
}
