import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `FloatingAction`: the floating button of a phone page.
class FloatingActionHarness extends Harness {
  FloatingActionHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FloatingActionHarness>(
    'плаваюча кнопка',
    _isButton,
    FloatingActionHarness.new,
  );

  static bool _isButton(Widget w) => w is FloatingAction;

  FloatingAction get _button => widgetAs<FloatingAction>();

  String get label => _button.label;

  /// Whether the label is shown beside the icon (not a circle).
  bool get isExtended => _button.extended;

  /// Whether it is on the screen and takes taps.
  bool get isShown => _button.shown;

  /// The visible size of the button itself (the pill or the circle).
  Size get buttonSize => first(WidgetHarness.ofType<Material>()).size;

  Rect get buttonRect => first(WidgetHarness.ofType<Material>()).rect;
}
