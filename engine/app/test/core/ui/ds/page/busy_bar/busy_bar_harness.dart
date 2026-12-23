import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `BusyBar`: the 2 px busy line.
class BusyBarHarness extends Harness {
  BusyBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BusyBarHarness>(
    'смуга зайнятості',
    _isBusyBar,
    BusyBarHarness.new,
  );

  static bool _isBusyBar(Widget w) => w is BusyBar;

  bool get isBusy => widgetAs<BusyBar>().busy;
}
