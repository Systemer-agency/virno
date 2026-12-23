import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/back_menu_anchor/back_menu_anchor.dart';

import '../../../../harness_core/harness.dart';

/// Drives `BackMenuAnchor`: a `MenuAnchor` whose open menu is a layer of
/// «назад». Its button is whatever the builder draws; the menu lives in the
/// overlay.
class BackMenuAnchorHarness extends Harness {
  BackMenuAnchorHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BackMenuAnchorHarness>(
    'меню (шар «Назад»)',
    _isAnchor,
    BackMenuAnchorHarness.new,
  );

  static bool _isAnchor(Widget w) => w is BackMenuAnchor;

  /// Whether its menu is open.
  bool get isOpen => tester
      .widget<MenuAnchor>(inside(find.byType(MenuAnchor)))
      .controller!
      .isOpen;

  /// A click on its button (the builder's), which opens or closes the menu.
  Future<void> toggle() async {
    await tester.tap(
      inside(find.byWidgetPredicate((w) => w is ButtonStyleButton)).first,
    );
    await settle();
  }

  /// A click beside the open menu, at the top-left corner of the window.
  Future<void> tapBeside() async {
    await tester.tapAt(const Offset(2, 2));
    await settle();
  }

  /// A click on the entry of the open menu with [label].
  Future<void> choose(String label) async {
    await tester.tap(find.widgetWithText(MenuItemButton, label));
    await settle();
  }
}
