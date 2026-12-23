// Tests `FingerLongPress`: a long press belongs to a finger or a pen. A mouse
// held down is still a click, the first finger after the mouse opens the menu
// immediately, and the semantics tree gets no action for it.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/input_mode/finger_long_press/finger_long_press.dart';
import 'package:oblik/core/ui/input_mode/finger_tap/finger_tap.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../ds/gallery_harness.dart';
import 'finger_long_press_harness.dart';

void main() {
  late List<String> heard;

  /// A place with its own tap (a card that expands, a cell that drills down)
  /// and a long press under it.
  Future<FingerLongPressHarness> pump(
    WidgetTester tester, {
    bool on = true,
  }) async {
    heard = [];
    final screen = await pumpComponent(
      tester,
      InputModeScope(
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => heard.add('tap'),
          child: FingerLongPress(
            onLongPressStart: on ? (_) => heard.add('hold') : null,
            child: const SizedBox(width: 200, height: 40),
          ),
        ),
      ),
    );
    return screen.first(FingerLongPressHarness.kind);
  }

  testWidgets('a finger held: the long press, not the tap', (tester) async {
    final place = await pump(tester);
    await place.touchAndHold();
    expect(heard, ['hold']);
  });

  testWidgets('the mouse held long is still a click', (tester) async {
    final place = await pump(tester);
    await place.clickAndHold();
    expect(heard, ['tap']);
  });

  testWidgets('the first finger after the mouse: the long press at once, '
      'whatever the mode of the layout', (tester) async {
    final place = await pump(tester);
    await place.click();
    expect(heard, ['tap']);
    // The tester's touch leaves the mouse mode on: the device decides, not the
    // mode.
    await place.longPress();
    expect(heard, ['tap', 'hold']);
  });

  testWidgets('a finger that moves is a scroll, not a long press', (
    tester,
  ) async {
    final place = await pump(tester);
    await place.touchAndDrag(const Offset(0, 60));
    expect(heard, isEmpty);
  });

  testWidgets('without a callback it is off: the tap of the place keeps the '
      'finger held', (tester) async {
    final place = await pump(tester, on: false);
    await place.touchAndHold();
    expect(heard, ['tap']);
  });

  testWidgets('no action in the semantics tree', (tester) async {
    final handle = tester.ensureSemantics();
    final place = await pump(tester);
    expect(place.longPressInSemantics, isFalse);
    handle.dispose();
  });

  group('above the tooltips of the mouse', () {
    // A tooltip that TooltipVisibility turns off is just its child, while a
    // shown one has a RawTooltip over it: switching the mode rebuilds a gesture
    // under it, and the first press after a change of device is lost. A debug
    // build reports this immediately.
    Widget under(Widget gesture, {required bool switched}) {
      final tooltip = Tooltip(message: 'Розшифрувати', child: gesture);
      return InputModeScope(
        child: switched
            ? TooltipVisibility(visible: true, child: tooltip)
            : tooltip,
      );
    }

    const box = SizedBox(width: 200, height: 40);

    testWidgets('a long press under a switched tooltip fails', (tester) async {
      await pumpComponent(
        tester,
        under(
          FingerLongPress(onLongPressStart: (_) {}, child: box),
          switched: true,
        ),
      );
      expect(tester.takeException(), isA<FlutterError>());
    });

    testWidgets('a finger tap under a switched tooltip fails', (tester) async {
      await pumpComponent(
        tester,
        under(FingerTap(onTap: () {}, child: box), switched: true),
      );
      expect(tester.takeException(), isA<FlutterError>());
    });

    testWidgets('above the tooltip, or under one nothing switches: fine', (
      tester,
    ) async {
      await pumpComponent(
        tester,
        InputModeScope(
          child: TooltipVisibility(
            visible: true,
            child: FingerLongPress(
              onLongPressStart: (_) {},
              child: const Tooltip(message: 'Розшифрувати', child: box),
            ),
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      await pumpComponent(
        tester,
        under(
          FingerLongPress(onLongPressStart: (_) {}, child: box),
          switched: false,
        ),
      );
      expect(tester.takeException(), isNull);
    });
  });
}
