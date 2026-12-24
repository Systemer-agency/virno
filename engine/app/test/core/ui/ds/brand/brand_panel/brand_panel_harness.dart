import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `BrandPanel`: the program's own side of the login window.
class BrandPanelHarness extends Harness {
  BrandPanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BrandPanelHarness>(
    'панель програми',
    _isPanel,
    BrandPanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is BrandPanel;

  String get title => widgetAs<BrandPanel>().title;

  /// The words of the points, top to bottom.
  List<String> get points => [
    for (final (_, text) in widgetAs<BrandPanel>().points) text,
  ];

  /// The blocks that come in one after another.
  List<DsEntranceHarness> get blocks => all(DsEntranceHarness.kind);

  /// The surface of the panel.
  BrandBackdropHarness get backdrop => first(BrandBackdropHarness.kind);

  /// The logo that writes itself.
  BrandLogoWritingHarness get logo => first(BrandLogoWritingHarness.kind);
}

/// `BrandBackdrop`: the surface of the identity with the pale check mark.
class BrandBackdropHarness extends Harness {
  BrandBackdropHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BrandBackdropHarness>(
    'тло програми',
    _isBackdrop,
    BrandBackdropHarness.new,
  );

  static bool _isBackdrop(Widget w) => w is BrandBackdrop;

  /// The surface under everything.
  Decoration get surface => tester
      .widget<DecoratedBox>(inside(find.byType(DecoratedBox)).first)
      .decoration;
}

/// `BrandLogoWriting`: the logo that appears from its left edge.
class BrandLogoWritingHarness extends Harness {
  BrandLogoWritingHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BrandLogoWritingHarness>(
    'логотип, що пишеться',
    _isWriting,
    BrandLogoWritingHarness.new,
  );

  static bool _isWriting(Widget w) => w is BrandLogoWriting;

  /// How much of the logo is written now, 0…1.
  double get shown {
    final clip = inside(find.byType(ClipRect)).evaluate().first;
    final size = (clip.renderObject! as RenderBox).size;
    return (clip.widget as ClipRect).clipper!.getClip(size).width / size.width;
  }
}
