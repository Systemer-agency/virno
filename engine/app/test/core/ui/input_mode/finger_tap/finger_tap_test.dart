// `FingerTap`: one tap of a finger acts at the lift; a mouse, a slide (a
// scroll) and a long press do not.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/input_mode/finger_tap/finger_tap.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../ds/gallery_harness.dart';
import 'finger_tap_harness.dart';

void main() {
  late int taps;

  Future<FingerTapHarness> pump(WidgetTester tester) async {
    taps = 0;
    final screen = await pumpComponent(
      tester,
      InputModeScope(
        child: FingerTap(
          onTap: () => taps++,
          child: const SizedBox(width: 200, height: 40),
        ),
      ),
    );
    return screen.first(FingerTapHarness.kind);
  }

  testWidgets('a finger taps once: it acts at the lift', (tester) async {
    final place = await pump(tester);
    await place.touch();
    expect(taps, 1);
  });

  testWidgets('the first finger after the mouse acts at once: at the lift '
      'the scope already gives the mode of the press', (tester) async {
    final place = await pump(tester);
    await place.click();
    await place.touch();
    expect(taps, 1);
  });

  testWidgets('the mouse does not', (tester) async {
    final place = await pump(tester);
    await place.click();
    expect(taps, 0);
  });

  testWidgets('a slide (a scroll) and a long press are not a tap', (
    tester,
  ) async {
    final place = await pump(tester);
    await place.slide(const Offset(0, 40));
    expect(taps, 0);
    await place.touchAndHold();
    expect(taps, 0);
  });
}
