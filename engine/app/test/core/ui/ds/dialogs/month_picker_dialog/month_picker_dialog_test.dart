import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// The answer of the last dialog opened by [_open]; `#open` while it is
/// still on screen.
Object? _answer;

Future<void> _pump(
  WidgetTester tester, {
  Size window = const Size(1600, 1000),
  bool web = false,
}) {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _answer = null;
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      // The web maps the arrows to scrolling.
      shortcuts: web
          ? {
              ...WidgetsApp.defaultShortcuts,
              const SingleActivator(LogicalKeyboardKey.arrowUp):
                  const ScrollIntent(direction: AxisDirection.up),
              const SingleActivator(LogicalKeyboardKey.arrowDown):
                  const ScrollIntent(direction: AxisDirection.down),
            }
          : null,
      home: const Scaffold(body: SizedBox.expand()),
    ),
  );
}

BuildContext _context(WidgetTester tester) =>
    ScreenHarness(tester).first(WidgetHarness.ofType<Scaffold>()).element;

/// Opens [future] (a `show…` call) and keeps its answer in [_answer].
Future<void> _open<T>(WidgetTester tester, Future<T?> future) async {
  _answer = #open;
  future.then((v) => _answer = v).ignore();
  await tester.pumpAndSettle();
}

/// The window of the dialog [key]: its Material sheet (the `Dialog`
/// widget itself spans the screen to centre it).
Rect _sheet(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(AppDialogHarness.kind, key).frameRect;

Size _dialogSize(WidgetTester tester, Key key) => _sheet(tester, key).size;

/// The widget with [key] itself.
WidgetHarness _keyed(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(WidgetHarness.kind, key);

void main() {
  group('showMonthPicker', () {
    Future<void> pick(WidgetTester tester, {String? today}) => _open(
      tester,
      showMonthPicker(_context(tester), Period(2026, 3), today: today),
    );

    testWidgets('the initial month has the focus: Enter takes it', (
      tester,
    ) async {
      await _pump(tester);
      await pick(tester);
      expect(_dialogSize(tester, const Key('month-picker')).width, 400);
      expect(
        _keyed(tester, const Key('month-3')).widgetAs<Widget>(),
        isA<FilledButton>(),
      );
      final screen = ScreenHarness(tester);
      expect(screen.monthPicker.chosenMonth, 3);
      expect(screen.single(MonthPickerDialogHarness.kind).year, 2026);
      await HarnessKeyboard(tester).enter();
      expect(_answer, Period(2026, 3));
      expect(screen.count(MonthPickerDialogHarness.kind), 0);
    });

    testWidgets('PageDown / PageUp switch the year; a month is chosen in '
        'the shown year', (tester) async {
      await _pump(tester);
      await pick(tester);
      await HarnessKeyboard(tester).pageDown();
      await HarnessKeyboard(tester).pageDown();
      await HarnessKeyboard(tester).pageUp();
      expect(ScreenHarness(tester), showsText('2027'));
      expect(ScreenHarness(tester).monthPicker.year, 2027);
      // The focus stays on the month, so ← then Enter takes February 2027.
      await HarnessKeyboard(tester).arrowLeft();
      await HarnessKeyboard(tester).enter();
      expect(_answer, Period(2027, 2));
      // Enter right after PageUp, before a frame: the year shown counts.
      await pick(tester);
      final keys = HarnessKeyboard(tester);
      await keys.send(LogicalKeyboardKey.pageUp);
      await keys.send(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(_answer, Period(2025, 3));
      await pick(tester);
      await HarnessKeyboard(tester).pageDown();
      await ScreenHarness(tester).monthPicker.choose(11);
      expect(_answer, Period(2027, 11));
    });

    testWidgets('«Поточний місяць» with the business date; Esc cancels', (
      tester,
    ) async {
      await _pump(tester);
      await pick(tester);
      expect(_keyed(tester, const Key('period-current')), isNotShown);
      await HarnessKeyboard(tester).escape();
      expect(_answer, isNull);
      await pick(tester, today: '2026-07-15');
      await ScreenHarness(tester).monthPicker.chooseCurrent();
      expect(_answer, Period(2026, 7));
    });
  });
}
