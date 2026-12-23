// The standard keys (AppCommands) and runAction without an ActionHost.
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/actions/run_action.dart';

import '../../../harness_core/harness.dart';
import '../ds/gallery_harness.dart';

AppAction _action(SingleActivator? key) =>
    AppAction(id: 'x', label: 'Створити', shortcut: key, run: () async => null);

/// How many times «create» was pressed.
int _created = 0;

void main() {
  test('the keys of keyboard.md read as the user reads them', () {
    expect(AppCommands.hint(AppCommands.create), 'Ins');
    expect(AppCommands.hint(AppCommands.copy), 'F9');
    expect(AppCommands.hint(AppCommands.open), 'F2');
    expect(AppCommands.hint(AppCommands.markDeletion), 'Del');
    expect(AppCommands.hint(AppCommands.save), 'Ctrl+S');
    expect(AppCommands.hint(AppCommands.submit), 'Ctrl+Enter');
    expect(AppCommands.hint(AppCommands.print), 'Ctrl+P');
    expect(AppCommands.hint(AppCommands.refresh), 'Ctrl+Shift+F5');
    expect(
      AppCommands.hint(
        const SingleActivator(LogicalKeyboardKey.keyF, alt: true),
      ),
      'Alt+F',
    );
    expect(
      AppCommands.hint(
        const SingleActivator(LogicalKeyboardKey.f4, shift: true),
      ),
      'Shift+F4',
    );
  });

  // ⌘ on a Mac, written as a Mac writes it.
  test('on a Mac the keys of the program take ⌘ and read as a Mac '
      'writes them', () {
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    try {
      expect(AppCommands.commandKey, isTrue);
      expect(AppCommands.save.meta && !AppCommands.save.control, isTrue);
      expect(AppCommands.hint(AppCommands.copyCells), '⌘C');
      expect(AppCommands.hint(AppCommands.copyWithHeaders), '⇧⌘C');
      expect(AppCommands.hint(AppCommands.selectAll), '⌘A');
      expect(AppCommands.hint(AppCommands.save), '⌘S');
      expect(AppCommands.hint(AppCommands.submit), '⌘↵');
      expect(AppCommands.hint(AppCommands.submitAndStay), '⇧⌘↵');
      expect(AppCommands.hint(AppCommands.print), '⌘P');
      expect(AppCommands.hint(AppCommands.savePdf), '⌥⌘P');
      expect(AppCommands.hint(AppCommands.palette), '⌘K');
      expect(AppCommands.hint(AppCommands.undo), '⌘Z');
      expect(AppCommands.hint(AppCommands.redo), '⇧⌘Z');
      // Shortcuts that stay on Ctrl are shown with ⌃: the function keys,
      // Ctrl+Ins.
      expect(AppCommands.hint(AppCommands.refresh), '⌃⇧F5');
      expect(AppCommands.hint(AppCommands.copyCellsIns), '⌃Ins');
      expect(AppCommands.hint(AppCommands.explain), '⇧F1');
      // No Ins on the keyboard of a Mac: its pair.
      expect(AppCommands.hint(AppCommands.create), '⌥=');
      expect(AppCommands.createKey, '⌥=');
      expect(AppCommands.hint(const CreateActivator(shift: true)), '⌥⇧=');
      expect(
        AppCommands.hint(
          const SingleActivator(LogicalKeyboardKey.keyF, alt: true),
        ),
        '⌥F',
      );
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  test('on Linux, Windows and the web of a PC the same keys are Ctrl', () {
    for (final platform in [TargetPlatform.linux, TargetPlatform.windows]) {
      debugDefaultTargetPlatformOverride = platform;
      try {
        expect(AppCommands.commandKey, isFalse);
        expect(AppCommands.hint(AppCommands.copyCells), 'Ctrl+C');
        expect(AppCommands.hint(AppCommands.copyWithHeaders), 'Ctrl+Shift+C');
        expect(AppCommands.hint(AppCommands.selectAll), 'Ctrl+A');
        expect(AppCommands.hint(AppCommands.submit), 'Ctrl+Enter');
        expect(AppCommands.hint(AppCommands.savePdf), 'Ctrl+Alt+P');
        expect(AppCommands.hint(AppCommands.palette), 'Ctrl+K');
        expect(AppCommands.hint(AppCommands.redo), 'Ctrl+Y');
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    }
  });

  testWidgets('Ins and its pair Alt+= are one key on every system; with '
      'another modifier they are not', (tester) async {
    final screen = await pumpComponent(
      tester,
      Focus(
        autofocus: true,
        onKeyEvent: (_, event) {
          if (AppCommands.isCreate(event)) _created++;
          return KeyEventResult.handled;
        },
        child: const SizedBox(),
      ),
    );
    final keys = screen.keys;
    for (final platform in [
      TargetPlatform.linux,
      TargetPlatform.windows,
      TargetPlatform.macOS,
    ]) {
      _created = 0;
      debugDefaultTargetPlatformOverride = platform;
      try {
        await keys.insertRow();
        await keys.insertRowByPair();
        expect(_created, 2, reason: '$platform');
        await keys.press(LogicalKeyboardKey.equal);
        await keys.altShift(LogicalKeyboardKey.equal);
        await keys.ctrl(LogicalKeyboardKey.equal);
        await keys.ctrl(LogicalKeyboardKey.insert);
        expect(_created, 2, reason: '$platform');
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    }
  });

  testWidgets('the label of a button carries its key', (tester) async {
    final screen = await pumpComponent(
      tester,
      Builder(
        builder: (context) => Column(
          children: [
            Text(
              AppCommands.labelOf(context, _action(AppCommands.create)),
              key: const Key('with-key'),
            ),
            Text(
              AppCommands.labelOf(context, _action(null)),
              key: const Key('without-key'),
            ),
          ],
        ),
      ),
    );
    String label(String key) =>
        screen.byKey(WidgetHarness.kind, Key(key)).value;
    expect(label('with-key'), 'Створити (Ins)');
    expect(label('without-key'), 'Створити');
  });

  testWidgets('runAction ignores a second call while the first runs', (
    tester,
  ) async {
    var runs = 0;
    final done = Completer<String?>();
    final action = AppAction(
      id: 'generate',
      label: 'Сформувати',
      run: () {
        runs++;
        return done.future;
      },
    );
    final screen = await pumpComponent(
      tester,
      Builder(
        builder: (context) => FilledButton(
          key: const Key('run'),
          onPressed: () => unawaited(runAction(context, action)),
          child: const Text('Сформувати'),
        ),
      ),
    );
    await screen.button(const Key('run')).tap();
    await screen.button(const Key('run')).tap();
    expect(runs, 1);
    done.complete('Сформовано');
    await screen.settle();
    expect(screen.snack.message, 'Сформовано');
    await screen.button(const Key('run')).tap();
    expect(runs, 2);
  });
}
