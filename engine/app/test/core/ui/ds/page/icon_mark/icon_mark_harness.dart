import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `IconMark`: a pictogram of ink, or one on the block of a status.
class IconMarkHarness extends Harness {
  IconMarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<IconMarkHarness>(
    'значок на підкладці',
    _isMark,
    IconMarkHarness.new,
  );

  static bool _isMark(Widget w) => w is IconMark;

  BoxDecoration? get _block {
    final box = inside(find.byType(DecoratedBox)).evaluate().firstOrNull;
    return (box?.widget as DecoratedBox?)?.decoration as BoxDecoration?;
  }

  /// The line of the pictogram; the light is under it.
  Icon get _icon => inside(find.byType(Icon)).evaluate().last.widget as Icon;

  IconData get icon => widgetAs<IconMark>().icon;

  /// The status the block speaks of; `null` is plain ink without a block.
  StatusTone? get tone => widgetAs<IconMark>().tone;

  /// The fill of the block, `null` without one, and the colour of the
  /// pictogram.
  Color? get fill => _block?.color;
  Color get ink => _icon.color!;

  /// The rounding of the block.
  double get radius => (_block!.borderRadius! as BorderRadius).topLeft.x;
}
