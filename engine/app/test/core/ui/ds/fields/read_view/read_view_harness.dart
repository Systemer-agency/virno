import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsReadView`: whether the fields under it are only read.
class DsReadViewHarness extends Harness {
  DsReadViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsReadViewHarness>(
    'перегляд без зміни',
    _isReadView,
    DsReadViewHarness.new,
  );

  static bool _isReadView(Widget w) => w is DsReadView;

  bool get isOn => widgetAs<DsReadView>().on;
}
