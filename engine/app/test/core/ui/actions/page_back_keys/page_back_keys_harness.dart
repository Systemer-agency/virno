import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/page_back_keys/page_back_keys.dart';

import '../../../../harness_core/harness.dart';

/// Drives `PageBackKeys`: Esc outside a field, Alt+← and the system «назад» of
/// the pages. The keys go to the focused widget, as a user presses them:
/// `keys.escape()` for Esc and `keys.back()` for Alt+←.
class PageBackKeysHarness extends Harness {
  PageBackKeysHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PageBackKeysHarness>(
    'клавіші «Назад»',
    _isKeys,
    PageBackKeysHarness.new,
  );

  static bool _isKeys(Widget w) => w is PageBackKeys;

  /// The system «назад» (the Android gesture or button), which is the engine's
  /// `popRoute`. Returns whether the program handled it (`false`: the system
  /// would close the program).
  Future<bool> systemBack() async {
    final taken = await tester.binding.handlePopRoute();
    await HarnessSettle.run(tester);
    return taken;
  }

  /// The side button «назад» of the mouse, pressed at [at] (by default in
  /// the middle of the pages).
  Future<void> mouseBack([Offset? at]) async {
    await tester.tapAt(
      at ?? tester.getCenter(root),
      buttons: kBackMouseButton,
      kind: PointerDeviceKind.mouse,
    );
    await HarnessSettle.run(tester);
  }
}
