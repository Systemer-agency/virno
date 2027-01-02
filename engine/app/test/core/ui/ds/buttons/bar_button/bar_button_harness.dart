import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `BarButton`: an entry of a bar or of a menu of the shell.
class BarButtonHarness extends ButtonHarness {
  BarButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BarButtonHarness>(
    'кнопка панелі',
    _isBarButton,
    BarButtonHarness.new,
  );

  static bool _isBarButton(Widget w) => w is BarButton;

  Material get _ground =>
      first(WidgetHarness.ofType<Material>()).widgetAs<Material>();

  /// The colour under what it shows.
  Color? get fill => _ground.color;

  /// The colour of what it shows, unless that has its own.
  Color? get ink => _ground.textStyle?.color;

  /// The corners of its ground.
  double get radius {
    final shape = _ground.shape! as RoundedRectangleBorder;
    return shape.borderRadius.resolve(TextDirection.ltr).topLeft.x;
  }

  /// The ground as it lies on the bar.
  Size get groundSize => first(WidgetHarness.ofType<Material>()).size;
}
