import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `BusyButton`: disabled with a spinner while busy.
class BusyButtonHarness extends ButtonHarness {
  BusyButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BusyButtonHarness>(
    'кнопка з виконанням',
    _isBusyButton,
    BusyButtonHarness.new,
  );

  static bool _isBusyButton(Widget w) => w is BusyButton;
}

/// Drives `DsSpinner`, the progress indicator of a busy button, the size of the
/// button's icon.
class DsSpinnerHarness extends Harness {
  DsSpinnerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsSpinnerHarness>(
    'індикатор виконання',
    _isSpinner,
    DsSpinnerHarness.new,
  );

  static bool _isSpinner(Widget w) => w is DsSpinner;

  /// The requested side length of the spinner (`DsSize.iconMd` by default).
  double get dimension => widgetAs<DsSpinner>().size;
}
