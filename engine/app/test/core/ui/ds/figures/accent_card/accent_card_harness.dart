import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `AccentCard`: the one card of a page painted as the side menu.
class AccentCardHarness extends Harness {
  AccentCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AccentCardHarness>(
    'виділена картка',
    _isCard,
    AccentCardHarness.new,
  );

  static bool _isCard(Widget w) => w is AccentCard;

  /// The surface of the card.
  Decoration get surface =>
      (inside(find.byType(DecoratedBox)).evaluate().first.widget
              as DecoratedBox)
          .decoration;

  /// The colour [text] on the card is drawn in.
  Color? inkOf(String text) => tester
      .renderObject<RenderParagraph>(inside(find.text(text)))
      .text
      .style
      ?.color;
}
