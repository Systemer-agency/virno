import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `ToolbarIconButton`: an icon command named by its tooltip.
class ToolbarIconButtonHarness extends ButtonHarness {
  ToolbarIconButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ToolbarIconButtonHarness>(
    'кнопка-значок',
    _isToolbar,
    ToolbarIconButtonHarness.new,
  );

  static bool _isToolbar(Widget w) => w is ToolbarIconButton;

  bool get isDense => widgetAs<ToolbarIconButton>().dense;
  IconData get icon => widgetAs<ToolbarIconButton>().icon;

  /// Taps with a finger near the top left corner of the button instead of its
  /// middle, to reach into the square a finger button takes (`touchTarget`).
  Future<void> touchCorner() async {
    final at = rect.topLeft + const Offset(2, 2);
    await HarnessFinger.press(() => tester.tapAt(at));
    await settle();
  }
}
