import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `StatusDot`: the connection indicator.
class StatusDotHarness extends Harness {
  StatusDotHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<StatusDotHarness>(
    'індикатор',
    _isDot,
    StatusDotHarness.new,
  );

  static bool _isDot(Widget w) => w is StatusDot;

  StatusTone get tone => widgetAs<StatusDot>().tone;
  String get tooltip => widgetAs<StatusDot>().tooltip;
}
