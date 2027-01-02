import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/core.dart';

/// `GlassIcon`: the picture of a section, of a document or of a work.
class GlassIconHarness extends Harness {
  GlassIconHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GlassIconHarness>(
    'скляна іконка',
    _isGlass,
    GlassIconHarness.new,
  );

  static bool _isGlass(Widget w) => w is GlassIcon;

  /// What is drawn.
  GlassIconData get picture => widgetAs<GlassIcon>().icon;

  /// Whether it stands for something that is not in use.
  bool get isFaded => widgetAs<GlassIcon>().faded;

  /// How much of it is seen.
  double get opacity {
    final over = all(WidgetHarness.ofType<Opacity>()).firstOrNull;
    return over?.widgetAs<Opacity>().opacity ?? 1;
  }
}
