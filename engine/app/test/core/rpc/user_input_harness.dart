// What the user does at the window, for `UserInputClock`
// (`lib/core/rpc/user_input.dart`): a key, a click, a mouse merely passing
// over, a scroll, all as real events through the bindings.
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class UserInputHarness {
  UserInputHarness(this.tester);

  final WidgetTester tester;
  TestGesture? _mouse;

  /// An empty window that receives the events.
  Future<void> pumpWindow() => tester.pumpWidget(
    const Directionality(
      textDirection: TextDirection.ltr,
      child: SizedBox.expand(),
    ),
  );

  Future<void> pressKey([LogicalKeyboardKey key = LogicalKeyboardKey.keyA]) =>
      tester.sendKeyEvent(key);

  /// [key] with the modifiers held.
  Future<void> pressCombo(
    LogicalKeyboardKey key, {
    bool control = false,
    bool shift = false,
  }) async {
    if (control) await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    if (control) await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  }

  Future<void> click([Offset at = const Offset(10, 10)]) => tester.tapAt(at);

  /// The mouse clicks at [at].
  Future<void> mouseClick([Offset at = const Offset(10, 10)]) =>
      tester.tapAt(at, kind: PointerDeviceKind.mouse);

  /// A finger taps at [at].
  Future<void> touch([Offset at = const Offset(20, 20)]) =>
      tester.tapAt(at, kind: PointerDeviceKind.touch);

  /// A mouse moves over the window without pressing anything.
  Future<void> hover([Offset to = const Offset(50, 50)]) async {
    final mouse = _mouse ??= await tester.createGesture(
      kind: PointerDeviceKind.mouse,
    );
    await mouse.addPointer(location: const Offset(5, 5));
    await mouse.moveTo(to);
    await mouse.removePointer();
  }

  /// The wheel scrolls at [at].
  Future<void> scroll([Offset at = const Offset(50, 50)]) =>
      tester.sendEventToBinding(
        PointerScrollEvent(position: at, scrollDelta: const Offset(0, 40)),
      );
}
