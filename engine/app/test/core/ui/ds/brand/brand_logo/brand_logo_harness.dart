import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `BrandLogo`: the vertical «chek / chek» of the identity.
class BrandLogoHarness extends Harness {
  BrandLogoHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BrandLogoHarness>(
    'логотип',
    _isLogo,
    BrandLogoHarness.new,
  );

  static bool _isLogo(Widget w) => w is BrandLogo;

  BrandLogoPainter get _painter =>
      tester.widget<CustomPaint>(inside(find.byType(CustomPaint))).painter!
          as BrandLogoPainter;

  /// The colour the letters are painted in.
  Color get color => _painter.color;

  /// What a screen reader hears.
  String get semanticsLabel => tester.getSemantics(root).label;
}
