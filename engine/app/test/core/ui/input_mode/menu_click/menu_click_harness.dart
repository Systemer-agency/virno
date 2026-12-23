import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/input_mode/menu_click/menu_click.dart';

import '../../../../harness_core/harness.dart';

/// Drives `MenuClick`, a place whose menu the right button of a mouse opens.
/// The gestures are those of every harness: `rightPress()` (the right button
/// held, the press alone), `rightClick()`, `ctrlClick()` (the right click of a
/// Mac), `click()`.
class MenuClickHarness extends Harness {
  MenuClickHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MenuClickHarness>(
    'меню правою кнопкою',
    _isMenuClick,
    MenuClickHarness.new,
  );

  static bool _isMenuClick(Widget w) => w is MenuClick;
}
