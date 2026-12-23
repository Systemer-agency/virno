import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/input_mode/finger_tap/finger_tap.dart';

import '../../../../harness_core/harness.dart';

/// `FingerTap`: the place a finger taps once (a cell of a grid).
class FingerTapHarness extends Harness {
  FingerTapHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FingerTapHarness>(
    'дотик пальцем',
    _isFingerTap,
    FingerTapHarness.new,
  );

  static bool _isFingerTap(Widget w) => w is FingerTap;

  /// A finger slides over it by [offset] (a scroll, not a tap).
  Future<void> slide(Offset offset) async {
    await HarnessFinger.press(() => tester.dragFrom(center, offset));
    await settle();
  }
}
