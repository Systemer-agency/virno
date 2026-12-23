import 'package:flutter/gestures.dart' show kDoubleTapMinTime;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

/// The calendar of a date field (`showAppDatePicker`, F4): the Material
/// `DatePickerDialog` with its keyboard and its double click
/// (`DatePickerKeys`, `core/ui/date_picker/`).
class DatePickerHarness extends Harness {
  DatePickerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DatePickerHarness>(
    'календар',
    _isDatePicker,
    DatePickerHarness.new,
  );

  static bool _isDatePicker(Widget w) => w is DatePickerDialog;

  /// The date the picker opened with.
  DateTime? get initialDate => widgetAs<DatePickerDialog>().initialDate;

  Finder _day(int day) {
    final cell = inside(find.text('$day'));
    if (cell.evaluate().isEmpty) {
      throw HarnessFailure('$description: немає дня $day.');
    }
    return lastOf(cell);
  }

  /// Clicks the day [day] of the month shown.
  Future<void> chooseDay(int day) async {
    await tester.tap(_day(day));
    await settle();
  }

  /// Clicks the day [day] twice within the double-click time.
  Future<void> doubleClickDay(int day) async {
    final cell = _day(day);
    await tester.tap(cell);
    await tester.pump(kDoubleTapMinTime);
    await tester.tap(cell);
    await settle();
  }

  /// Clicks the day [first], then the day [second] within the
  /// double-click time: two days, no double click.
  Future<void> clickTwoDays(int first, int second) async {
    await tester.tap(_day(first));
    await tester.pump(kDoubleTapMinTime);
    await tester.tap(_day(second));
    await settle();
  }

  /// The buttons of the calendar: cancel, then confirm.
  List<ButtonHarness> get _buttons =>
      all(ButtonHarness.kind).where((b) => b.look == ButtonLook.text).toList();

  /// Confirms the chosen day (the last text button).
  Future<void> confirm() => _buttons.last.tap();

  /// Cancels (the text button before the confirmation).
  Future<void> cancel() => _buttons[_buttons.length - 2].tap();
}
