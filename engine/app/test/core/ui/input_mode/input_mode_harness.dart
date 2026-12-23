import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../harness_core/core.dart';

/// Drives [InputModeScope]: the input mode that the app below it is currently
/// in.
class InputModeScopeHarness extends Harness {
  InputModeScopeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<InputModeScopeHarness>(
    'режим вводу',
    _isScope,
    InputModeScopeHarness.new,
  );

  static bool _isScope(Widget w) => w is InputModeScope;

  /// What [InputModeScope.of] returns to the widgets under the scope.
  InputMode get mode {
    final scope = tester.widget<InputModeScope>(root);
    return InputModeScope.of(
      tester.element(
        find.descendant(of: root, matching: find.byWidget(scope.child)).first,
      ),
    );
  }
}

/// Simulates the browser page under the app, to test the order of events
/// ([InputModeScope.platformPresses]). The page sees a press before the app
/// does. With semantics on (a screen reader, the test driver), the web engine
/// holds back the press on a tappable node for up to 200 ms (`ClickDebouncer`)
/// while frames keep running, and the app gets the press only after that, at
/// the spot where the finger landed.
class InputModePage {
  InputModePage._();

  void Function(InputMode mode)? _onPress;
  void Function(InputMode mode, Duration held)? _onRelease;

  /// Puts a page under the app pumped after it, till the end of the test.
  static InputModePage install() {
    final page = InputModePage._();
    final before = InputModeScope.platformPresses;
    InputModeScope.platformPresses = ({required onPress, required onRelease}) {
      page
        .._onPress = onPress
        .._onRelease = onRelease;
      return () {
        page
          .._onPress = null
          .._onRelease = null;
      };
    };
    addTearDown(() => InputModeScope.platformPresses = before);
    return page;
  }

  /// Taps [target] with a finger as in a browser with semantics on: the page
  /// sees the finger land, frames run while it [rests], the page sees it lift,
  /// and only then does the app get the press and the lift where the finger
  /// landed ([HarnessFinger]).
  Future<void> touch(
    Harness target, {
    Duration rests = const Duration(milliseconds: 80),
  }) async {
    final tester = target.tester;
    final at = target.center;
    await HarnessFinger.press(() async {
      _onPress?.call(InputMode.touch);
      await tester.pump();
      await tester.pump(rests);
      _onRelease?.call(InputMode.touch, rests);
      await tester.tapAt(at);
    });
    await _settle(tester);
  }

  /// A finger that the page sees but the app never gets as a press: with
  /// semantics on, the engine has given the app the «pressed» action of the
  /// node under it instead, or the finger landed outside the app.
  Future<void> touchOnlyThePage(WidgetTester tester) async {
    await HarnessFinger.press(() async {
      _onPress?.call(InputMode.touch);
      await tester.pump();
      _onRelease?.call(InputMode.touch, Duration.zero);
    });
    await _settle(tester);
  }

  /// Waits past the time the scope gives the page to hand the press over.
  static Future<void> _settle(WidgetTester tester) async {
    await tester.pump(const Duration(milliseconds: 400));
    await tester.pumpAndSettle();
  }
}

/// A finger rests on [target] for [rests], while frames run, then lifts: a
/// person's tap is not an instant press and release ([Harness.touch]).
Future<void> touchResting(
  Harness target, {
  Duration rests = const Duration(milliseconds: 80),
}) async {
  final tester = target.tester;
  final at = target.center;
  await HarnessFinger.press(() async {
    final finger = await tester.startGesture(at);
    await tester.pump();
    await tester.pump(rests);
    await finger.up();
  });
  await tester.pump(const Duration(milliseconds: 400));
  await tester.pumpAndSettle();
}

/// A finger long press on [target] that a busy page delivers to the app late:
/// the press and the lift arrive together, [held] apart by the event clock. The
/// gestures measure time with timers and see a tap (`InputModeScope.heldLong`).
Future<void> longPressDeliveredLate(
  Harness target, {
  Duration held = const Duration(milliseconds: 900),
}) async {
  final tester = target.tester;
  final at = target.center;
  await HarnessFinger.press(() async {
    final finger = await tester.createGesture();
    await finger.down(at, timeStamp: const Duration(seconds: 1));
    await finger.up(timeStamp: const Duration(seconds: 1) + held);
  });
  await tester.pump(const Duration(milliseconds: 400));
  await tester.pumpAndSettle();
}
