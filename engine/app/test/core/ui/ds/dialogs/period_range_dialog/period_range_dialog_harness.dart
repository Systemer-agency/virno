import 'package:flutter/gestures.dart' show kDoubleTapMinTime;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period_range.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `showPeriodRangeDialog`: the ready periods and the calendar of two
/// months (one on a phone), «Застосувати».
class PeriodRangeDialogHarness extends AppDialogHarness {
  PeriodRangeDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PeriodRangeDialogHarness>(
    'вікно періоду',
    _isPeriodDialog,
    PeriodRangeDialogHarness.new,
  );

  static bool _isPeriodDialog(Widget w) => w is PeriodRangeDialog;

  /// The entry of the preset period [preset].
  WidgetHarness preset(PeriodPreset preset) =>
      byKey(WidgetHarness.kind, PeriodRangeDialog.presetKey(preset));

  /// The preset period that has the keyboard focus, `null` if none.
  PeriodPreset? get focusedPreset {
    for (final p in PeriodPreset.values) {
      if (preset(p).hasFocus) return p;
    }
    return null;
  }

  /// The preset period marked as matching the current period.
  PeriodPreset? get selectedPreset {
    for (final p in PeriodPreset.values) {
      final w = preset(p).element;
      for (final e in [w, ...descendantsOf(w)]) {
        final x = e.widget;
        if ((x is ListTile && x.selected) || (x is ChoiceChip && x.selected)) {
          return p;
        }
      }
    }
    return null;
  }

  /// Whether the ready periods are chips over the calendar (a phone).
  bool get presetsAsChips =>
      descendantsOf(preset(PeriodPreset.values.first).element)
          .any((e) => e.widget is ChoiceChip);

  /// The titles of the months shown («Березень 2026»).
  List<String> get months => [
    for (var i = 0; i < 2; i++)
      if (hasKeyed(Key('period-month-$i')))
        byKey(WidgetHarness.kind, Key('period-month-$i')).value,
  ];

  /// The cell of the day [day].
  WidgetHarness day(DateTime day) =>
      byKey(WidgetHarness.kind, PeriodRangeDialog.dayKey(day));

  /// The line that shows the chosen period («01.03.2026 — 31.03.2026»).
  String get summary =>
      byKey(WidgetHarness.kind, PeriodRangeDialog.summaryKey).value;

  /// «Застосувати».
  ButtonHarness get applyButton =>
      byKey(ButtonHarness.kind, PeriodRangeDialog.applyKey);

  Future<void> choosePreset(PeriodPreset p) => preset(p).tap();

  Future<void> clickDay(DateTime d) => day(d).tap();

  /// Two clicks on the day [d] within the double-click time.
  Future<void> doubleClickDay(DateTime d) async {
    final cell = day(d);
    await tester.tap(cell.root);
    await tester.pump(kDoubleTapMinTime);
    await tester.tap(cell.root);
    await settle();
  }

  Future<void> previousMonth() =>
      byKey(WidgetHarness.kind, const Key('period-month-previous')).tap();

  Future<void> nextMonth() =>
      byKey(WidgetHarness.kind, const Key('period-month-next')).tap();

  Future<void> apply() => applyButton.tap();
}

/// Lookups for the period window.
extension PeriodRangeDialogLookup on Harness {
  /// The top-most window of a period.
  PeriodRangeDialogHarness get periodDialog =>
      screen.last(PeriodRangeDialogHarness.kind);
}
