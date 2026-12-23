import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/format/period_range.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// The answer of the window opened by [_open]; `#open` while it is on the
/// screen.
Object? _answer;

final _today = DateTime(2026, 3, 20);
final _working = Period(2026, 2);

Future<PeriodRangeDialogHarness> _open(
  WidgetTester tester, {
  PeriodRange? initial,
  Size window = const Size(1440, 900),
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _answer = null;
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: const Scaffold(body: SizedBox.expand()),
    ),
  );
  final screen = ScreenHarness(tester);
  final context = screen.first(WidgetHarness.ofType<Scaffold>()).element;
  _answer = #open;
  showPeriodRangeDialog(
    context,
    initial: initial,
    today: _today,
    working: _working,
  ).then((v) => _answer = v).ignore();
  await tester.pumpAndSettle();
  return screen.periodDialog;
}

PeriodRange _r(String from, String to) =>
    PeriodRange(DateTime.parse(from), DateTime.parse(to));

void main() {
  testWidgets('the ready periods beside the calendar of two months', (
    tester,
  ) async {
    final window = await _open(tester, initial: _r('2026-03-01', '2026-03-31'));
    expect(window.title, 'Період');
    expect(window.months, ['Березень 2026', 'Квітень 2026']);
    expect(window.presetsAsChips, isFalse);
    // The period of the field is «Цей місяць», so it is marked and has the
    // focus.
    expect(window.selectedPreset, PeriodPreset.thisMonth);
    expect(window.focusedPreset, PeriodPreset.thisMonth);
    expect(window.summary, '01.03.2026 — 31.03.2026');
    // An entry shows only its name, and its days are in its hint.
    expect(
      window.preset(PeriodPreset.lastQuarter),
      showsText('Минулий квартал'),
    );
    expect(
      window.preset(PeriodPreset.lastQuarter),
      hidesTextContaining('01.10.2025'),
    );
    expect(
      window.preset(PeriodPreset.lastQuarter),
      showsTooltip('01.10.2025 — 31.12.2025'),
    );
  });

  // A screen reader still reads out the days of a preset period.
  testWidgets('a screen reader says the days of a ready period', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final window = await _open(tester, initial: _r('2026-03-01', '2026-03-31'));
    expect(
      window.screen.semanticsTextOf('action:period-preset-lastQuarter'),
      allOf(contains('Минулий квартал'), contains('01.10.2025 — 31.12.2025')),
    );
    semantics.dispose();
  });

  // A ready period is one click
  testWidgets('a click on a ready period takes it and closes the window', (
    tester,
  ) async {
    final window = await _open(tester);
    await window.choosePreset(PeriodPreset.lastMonth);
    expect(window, isNotShown);
    expect(_answer, _r('2026-02-01', '2026-02-28'));
  });

  testWidgets('↓ and Enter take a ready period from the keyboard', (
    tester,
  ) async {
    final window = await _open(tester);
    expect(window.focusedPreset, PeriodPreset.thisMonth);
    await window.keys.arrowDown();
    expect(window.focusedPreset, PeriodPreset.lastMonth);
    await window.keys.enter();
    expect(_answer, _r('2026-02-01', '2026-02-28'));
  });

  testWidgets('two clicks in the calendar: the start, then the end', (
    tester,
  ) async {
    final window = await _open(tester, initial: _r('2026-03-01', '2026-03-31'));
    await window.clickDay(DateTime(2026, 3, 12));
    expect(window.summary, 'Виберіть кінець періоду');
    expect(window.applyButton.isEnabled, isFalse);
    // A day before the start: the two swap.
    await window.clickDay(DateTime(2026, 3, 5));
    expect(window.summary, '05.03.2026 — 12.03.2026');
    // The second month: the end in April.
    await window.clickDay(DateTime(2026, 3, 30));
    await window.clickDay(DateTime(2026, 4, 3));
    expect(window.summary, '30.03.2026 — 03.04.2026');
    await window.apply();
    expect(_answer, _r('2026-03-30', '2026-04-03'));
  });

  // A double click on a day takes that one day immediately.
  testWidgets('a double click on a day takes that day', (tester) async {
    final window = await _open(tester);
    await window.doubleClickDay(DateTime(2026, 3, 10));
    expect(window, isNotShown);
    expect(_answer, _r('2026-03-10', '2026-03-10'));
  });

  testWidgets('the calendar from the keyboard: arrows, Enter, Ctrl+Enter', (
    tester,
  ) async {
    final window = await _open(tester, initial: _r('2026-03-02', '2026-03-31'));
    // Tab leaves the preset periods for the calendar, with its cursor on the
    // start of the period.
    await window.keys.tab();
    await window.keys.enter(); // 02.03 — the start
    await window.keys.arrowDown(); // 09.03
    await window.keys.arrowRight(); // 10.03
    await window.keys.enter(); // the end
    expect(window.summary, '02.03.2026 — 10.03.2026');
    // PageDown: a month later, the calendar follows the cursor
    await window.keys.press(LogicalKeyboardKey.pageDown);
    await window.keys.press(LogicalKeyboardKey.pageDown);
    expect(window.months, ['Квітень 2026', 'Травень 2026']);
    await window.keys.ctrl(LogicalKeyboardKey.enter);
    expect(_answer, _r('2026-03-02', '2026-03-10'));
  });

  testWidgets('‹ › switch the months; Esc closes without a change', (
    tester,
  ) async {
    final window = await _open(tester);
    await window.previousMonth();
    expect(window.months, ['Лютий 2026', 'Березень 2026']);
    await window.nextMonth();
    await window.nextMonth();
    expect(window.months, ['Квітень 2026', 'Травень 2026']);
    await window.keys.escape();
    expect(window, isNotShown);
    expect(_answer, isNull);
  });

  testWidgets('a phone: the ready periods over one month', (tester) async {
    final window = await _open(tester, window: const Size(390, 844));
    expect(window.presetsAsChips, isTrue);
    expect(window.months, ['Березень 2026']);
    // The same rule as in the column: the entry shows the name, and the days
    // are in the hint.
    expect(window.preset(PeriodPreset.yearToDate), showsText('З початку року'));
    expect(
      window.preset(PeriodPreset.yearToDate),
      showsTooltip('01.01.2026 — 20.03.2026'),
    );
    await window.choosePreset(PeriodPreset.yearToDate);
    expect(_answer, _r('2026-01-01', '2026-03-20'));
  });
}
