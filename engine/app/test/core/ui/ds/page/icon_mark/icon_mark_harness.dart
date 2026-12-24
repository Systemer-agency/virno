import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `IconMark`: a pictogram on a rounded block of the accent.
class IconMarkHarness extends Harness {
  IconMarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<IconMarkHarness>(
    'значок на підкладці',
    _isMark,
    IconMarkHarness.new,
  );

  static bool _isMark(Widget w) => w is IconMark;

  BoxDecoration get _block {
    final box = inside(find.byType(DecoratedBox)).evaluate().first;
    return (box.widget as DecoratedBox).decoration as BoxDecoration;
  }

  Icon get _icon => inside(find.byType(Icon)).evaluate().first.widget as Icon;

  IconData get icon => widgetAs<IconMark>().icon;

  /// The status the block speaks of; `null` is the accent of the theme.
  StatusTone? get tone => widgetAs<IconMark>().tone;

  /// The fill of the block and the colour of the pictogram.
  Color get fill => _block.color!;
  Color get ink => _icon.color!;

  /// The rounding of the block.
  double get radius => (_block.borderRadius! as BorderRadius).topLeft.x;
}
