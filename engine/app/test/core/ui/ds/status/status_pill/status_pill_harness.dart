import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `StatusPill`: a label on the fill of a tone.
class StatusPillHarness extends Harness {
  StatusPillHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<StatusPillHarness>(
    'плашка статусу',
    _isPill,
    StatusPillHarness.new,
  );

  static bool _isPill(Widget w) => w is StatusPill;

  StatusTone get tone => widgetAs<StatusPill>().tone;
  String get label => widgetAs<StatusPill>().label;

  /// The fill of the pill.
  Color? get backgroundColor {
    for (final d in descendantsOf(element)) {
      final w = d.widget;
      if (w is DecoratedBox && w.decoration is ShapeDecoration) {
        return (w.decoration as ShapeDecoration).color;
      }
    }
    return null;
  }
}
