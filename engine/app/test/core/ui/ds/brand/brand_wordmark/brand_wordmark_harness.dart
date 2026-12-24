import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `BrandWordmark`, the word «virno» of the logo in a line of text.
class BrandWordmarkHarness extends Harness {
  BrandWordmarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BrandWordmarkHarness>(
    'слово логотипа',
    _isWordmark,
    BrandWordmarkHarness.new,
  );

  static bool _isWordmark(Widget w) => w is BrandWordmark;

  BrandLogoPainter get _painter =>
      tester.widget<CustomPaint>(inside(find.byType(CustomPaint))).painter!
          as BrandLogoPainter;

  /// The colour the letters are painted in.
  Color get color => _painter.color;

  /// The colour the check mark is painted in.
  Color get tickColor => _painter.tickColor;

  /// The name the wordmark spells (what it gives a screen reader).
  String get label => widgetAs<BrandWordmark>().label;

  /// What a screen reader hears.
  String get semanticsLabel => tester.getSemantics(root).label;
}
