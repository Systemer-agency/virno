import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `LiftCard`: a card that opens something.
class LiftCardHarness extends Harness {
  LiftCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<LiftCardHarness>(
    'картка-кнопка',
    _isCard,
    LiftCardHarness.new,
  );

  static bool _isCard(Widget w) => w is LiftCard;

  Card get _card => inside(find.byType(Card)).evaluate().first.widget as Card;

  BorderSide get _side => (_card.shape! as RoundedRectangleBorder).side;

  /// Whether the card is risen now (the mouse is over it).
  bool get isRaised => stateAs<LiftCardState>().isRaised;

  /// The depth of the card.
  double get elevation => _card.elevation!;

  /// The edge of the card.
  Color get edge => _side.color;
  double get edgeWidth => _side.width;
}
