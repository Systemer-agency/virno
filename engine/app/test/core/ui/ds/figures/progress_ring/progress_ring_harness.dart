import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `ProgressRing`: how much of a whole is done.
class ProgressRingHarness extends Harness {
  ProgressRingHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ProgressRingHarness>(
    'кільце виконаного',
    _isRing,
    ProgressRingHarness.new,
  );

  static bool _isRing(Widget w) => w is ProgressRing;

  /// The share that is done, 0…1.
  double get share => widgetAs<ProgressRing>().share;

  /// The share the ring draws now, on its way to [share].
  double get drawnShare {
    final ring = inside(
      find.byWidgetPredicate(
        (w) => w is CustomPaint && w.painter is RingPainter,
      ),
    ).evaluate().first;
    return ((ring.widget as CustomPaint).painter! as RingPainter).share;
  }
}
