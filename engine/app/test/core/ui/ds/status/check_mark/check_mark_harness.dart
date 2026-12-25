import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `CheckMark`: the green check mark «звірено».
class CheckMarkHarness extends Harness {
  CheckMarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CheckMarkHarness>(
    'галочка',
    _isMark,
    CheckMarkHarness.new,
  );

  static bool _isMark(Widget w) => w is CheckMark;

  /// How much of the mark is written now, 0…1.
  double get written => stateAs<CheckMarkState>().written;

  /// The colour it is painted in.
  Color get color =>
      (tester.widget<CustomPaint>(inside(find.byType(CustomPaint))).painter!
              as CheckMarkPainter)
          .color;

  /// What a screen reader hears.
  String get semanticsLabel => tester.getSemantics(root).label;
}
