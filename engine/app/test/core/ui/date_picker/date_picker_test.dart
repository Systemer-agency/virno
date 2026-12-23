import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';

import '../../../harness_core/harness.dart';

/// The answer of the calendar opened by [_open]; `#open` while it is on
/// the screen.
Object? _answer;

Future<void> _pump(WidgetTester tester) {
  _answer = null;
  return tester.pumpWidget(
    const MaterialApp(home: Scaffold(body: SizedBox.expand())),
  );
}

Future<void> _open(WidgetTester tester) async {
  final context = ScreenHarness(tester)
      .first(WidgetHarness.ofType<Scaffold>())
      .element;
  _answer = #open;
  showAppDatePicker(
    context: context,
    initialDate: DateTime(2026, 3, 15),
  ).then((v) => _answer = v).ignore();
  await tester.pumpAndSettle();
}

void main() {
  // A double click on a day takes it and closes the calendar, as in
  // BAS; one click only chooses the day.
  testWidgets('a double click on a day takes it and closes the calendar', (
    tester,
  ) async {
    await _pump(tester);
    await _open(tester);
    final screen = ScreenHarness(tester);
    await screen.datePicker.doubleClickDay(20);
    expect(screen.datePicker, isNotShown);
    expect(_answer, DateTime(2026, 3, 20));
  });

  testWidgets('one click only chooses the day: «OK» takes it', (tester) async {
    await _pump(tester);
    await _open(tester);
    final screen = ScreenHarness(tester);
    await screen.datePicker.chooseDay(20);
    expect(screen.datePicker, isShown);
    expect(_answer, #open);
    await screen.datePicker.confirm();
    expect(_answer, DateTime(2026, 3, 20));
  });

  testWidgets('two clicks on two days in a moment are no double click', (
    tester,
  ) async {
    await _pump(tester);
    await _open(tester);
    final screen = ScreenHarness(tester);
    await screen.datePicker.clickTwoDays(20, 27);
    expect(screen.datePicker, isShown);
    await screen.datePicker.confirm();
    expect(_answer, DateTime(2026, 3, 27));
  });

  // The calendar opens on its day; Enter takes it.
  testWidgets('Enter on the day of the calendar takes it', (tester) async {
    await _pump(tester);
    await _open(tester);
    final screen = ScreenHarness(tester);
    await screen.keys.arrowRight();
    await screen.keys.enter();
    expect(screen.datePicker, isNotShown);
    expect(_answer, DateTime(2026, 3, 16));
  });
}
