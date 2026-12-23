import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// [TooltipEscape] at the root of the app: Esc of a dialog or a list is
/// not spent on a hint under the mouse.
class TooltipEscapeHarness extends Harness {
  TooltipEscapeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TooltipEscapeHarness>(
    'Esc підказки',
    _isEscape,
    TooltipEscapeHarness.new,
  );

  static bool _isEscape(Widget w) => w is TooltipEscape;

  /// Presses Esc where the focus is; whether some widget took the key.
  Future<bool> escape() async {
    final taken = await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle();
    return taken;
  }
}
