import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsLoadingDelay`: a sign of loading seen only past the threshold.
class DsLoadingDelayHarness extends Harness {
  DsLoadingDelayHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsLoadingDelayHarness>(
    'поріг завантаження',
    _isDelay,
    DsLoadingDelayHarness.new,
  );

  static bool _isDelay(Widget w) => w is DsLoadingDelay;

  /// Whether the threshold has passed and the sign is seen.
  bool get isShown => stateAs<DsLoadingDelayState>().isShown;

  Element get _visibility => inside(find.byType(Visibility)).evaluate().first;

  /// Whether the loading indicator is painted now.
  bool get isPainted => (_visibility.widget as Visibility).visible;

  /// Whether animations below it may run (a spinner requests frames).
  bool get animates => TickerMode.valuesOf(_visibility).enabled;
}
