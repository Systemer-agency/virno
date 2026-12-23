import 'package:flutter/semantics.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/input_mode/finger_long_press/finger_long_press.dart';

import '../../../../harness_core/harness.dart';

/// Drives `FingerLongPress`, the place a finger holds for its menu. The
/// gestures are those of every harness: `touchAndHold()` (a finger),
/// `longPress()` (the tester's touch, which leaves the mode unchanged),
/// `clickAndHold()` (a slow mouse click), `click()`, `touchAndDrag()`.
class FingerLongPressHarness extends Harness {
  FingerLongPressHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FingerLongPressHarness>(
    'довгий натиск пальцем',
    _isFingerLongPress,
    FingerLongPressHarness.new,
  );

  static bool _isFingerLongPress(Widget w) => w is FingerLongPress;

  /// Whether the node of the semantics tree at the place offers a long
  /// press (semantics on).
  bool get longPressInSemantics => tester
      .getSemantics(root)
      .getSemanticsData()
      .hasAction(SemanticsAction.longPress);
}
