import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `showMonthPicker`: the year switcher, twelve months, «Поточний
/// місяць».
class MonthPickerDialogHarness extends AppDialogHarness {
  MonthPickerDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MonthPickerDialogHarness>(
    'вибір місяця',
    _isMonthPicker,
    MonthPickerDialogHarness.new,
  );

  static bool _isMonthPicker(Widget w) => w is MonthPickerDialog;

  /// The year shown.
  int get year => int.parse(
    byKey(WidgetHarness.kind, const Key('month-picker-year')).value,
  );

  /// The button of [month] (1–12).
  ButtonHarness month(int month) =>
      byKey(ButtonHarness.kind, Key('month-$month'));

  /// The month whose button has the focus (1–12), `null` if none.
  int? get focusedMonth {
    for (var m = 1; m <= 12; m++) {
      if (month(m).hasFocus) return m;
    }
    return null;
  }

  /// The month marked as chosen (filled).
  int? get chosenMonth {
    for (var m = 1; m <= 12; m++) {
      if (month(m).look == ButtonLook.filled) return m;
    }
    return null;
  }

  ButtonHarness get currentMonthButton =>
      byKey(ButtonHarness.kind, const Key('period-current'));

  Future<void> previousYear() =>
      byKey(ButtonHarness.kind, const Key('month-picker-previous')).tap();

  Future<void> nextYear() =>
      byKey(ButtonHarness.kind, const Key('month-picker-next')).tap();

  Future<void> choose(int m) => month(m).tap();

  Future<void> chooseCurrent() => currentMonthButton.tap();
}
