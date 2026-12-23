// A client call counts as made without the user when nothing has been pressed,
// clicked or scrolled for `quiet`.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/user_input.dart';

import 'user_input_harness.dart';

void main() {
  test('the start of the client is an input; a quiet window makes the '
      'calls background ones until the next input', () {
    var now = DateTime(2026, 11, 18, 9);
    final clock = UserInputClock(now: () => now);
    expect(clock.isBackground, isFalse, reason: 'the first calls of the app');
    now = now.add(UserInputClock.defaultQuiet);
    expect(clock.isBackground, isFalse);
    now = now.add(const Duration(seconds: 1));
    expect(clock.isBackground, isTrue);
    clock.touch();
    expect(clock.isBackground, isFalse);
  });

  testWidgets('a key, a click and a scroll are inputs; a mouse passing '
      'over the window is not', (tester) async {
    var now = DateTime(2026, 11, 18, 9);
    final clock = UserInputClock(
      now: () => now,
      quiet: const Duration(minutes: 1),
    )..install();
    addTearDown(clock.uninstall);
    final person = UserInputHarness(tester);
    await person.pumpWindow();
    void away() => now = now.add(const Duration(minutes: 2));

    away();
    expect(clock.isBackground, isTrue);
    await person.pressKey();
    expect(clock.isBackground, isFalse, reason: 'a key');

    away();
    await person.click();
    expect(clock.isBackground, isFalse, reason: 'a click');

    away();
    await person.hover();
    expect(clock.isBackground, isTrue, reason: 'a hover only');
    await person.scroll();
    expect(clock.isBackground, isFalse, reason: 'a scroll');

    away();
    clock.uninstall();
    await person.pressKey();
    expect(clock.isBackground, isTrue, reason: 'no longer listening');
  });

  testWidgets('the last press: a key with its combination, never a typed '
      'character; the mouse; a finger', (tester) async {
    var now = DateTime(2026, 12, 20, 9);
    final clock = UserInputClock(now: () => now)..install();
    addTearDown(clock.uninstall);
    final person = UserInputHarness(tester);
    await person.pumpWindow();
    expect(clock.lastVia, isNull);

    await person.pressKey(LogicalKeyboardKey.f2);
    expect(clock.lastVia, InputVia.key);
    expect(clock.lastCombo, 'F2');
    await person.pressCombo(LogicalKeyboardKey.enter, control: true);
    expect(clock.lastCombo, 'Ctrl+Enter');
    await person.pressCombo(LogicalKeyboardKey.f4, shift: true);
    expect(clock.lastCombo, 'Shift+F4');
    await person.pressKey(LogicalKeyboardKey.insert);
    expect(clock.lastCombo, 'Ins');
    await person.pressCombo(LogicalKeyboardKey.keyS, control: true);
    expect(clock.lastCombo, 'Ctrl+S');
    // A typed letter or digit is no combination.
    await person.pressKey(LogicalKeyboardKey.keyA);
    expect(clock.lastVia, InputVia.key);
    expect(clock.lastCombo, isNull);
    await person.pressKey(LogicalKeyboardKey.digit7);
    expect(clock.lastCombo, isNull);

    await person.mouseClick();
    expect(clock.lastVia, InputVia.mouse);
    expect(clock.lastCombo, isNull);
    await person.touch();
    expect(clock.lastVia, InputVia.touch);

    expect(clock.viaWithin(const Duration(seconds: 2)), InputVia.touch);
    now = now.add(const Duration(seconds: 3));
    expect(clock.viaWithin(const Duration(seconds: 2)), isNull);
  });
}
