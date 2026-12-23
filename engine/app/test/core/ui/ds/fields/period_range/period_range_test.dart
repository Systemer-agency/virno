import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/format/period_range.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/fixtures.dart';
import '../../gallery_harness.dart';

const _from = FieldMeta(
  name: 'from',
  label: 'Початок періоду',
  kind: FieldKind.date,
  required: true,
);
const _to = FieldMeta(
  name: 'to',
  label: 'Кінець періоду',
  kind: FieldKind.date,
  required: true,
);

typedef _Change = (String field, Object? value, bool commit);

/// The values of the two ends and every change reported.
class _State {
  final values = <String, Object?>{'from': '2026-03-01', 'to': '2026-03-31'};
  final changes = <_Change>[];

  List<_Change> get commits => [
    for (final c in changes)
      if (c.$3) c,
  ];
}

class _Host extends StatefulWidget {
  const _Host(this.state);

  final _State state;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  @override
  Widget build(BuildContext context) => Column(
    children: [
      SizedBox(
        width: 360,
        child: DsPeriodRangeField(
          from: _from,
          to: _to,
          fromValue: widget.state.values['from'],
          toValue: widget.state.values['to'],
          onChanged: (field, value, {required commit}) => setState(() {
            widget.state.values[field] = value;
            widget.state.changes.add((field, value, commit));
          }),
        ),
      ),
      const TextField(key: Key('after')),
    ],
  );
}

class _FixedPeriod extends WorkingPeriodNotifier {
  @override
  Period build() => Period(2026, 2);
}

Future<(_State, DsPeriodRangeFieldHarness)> _pump(
  WidgetTester tester, {
  Map<String, Object?>? values,
  Map<ShortcutActivator, Intent>? shortcuts,
}) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = const Size(1440, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final state = _State();
  if (values != null) {
    state.values
      ..clear()
      ..addAll(values);
  }
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(standardRpc()),
        businessTodayProvider.overrideWithValue('2026-03-20'),
        workingPeriodProvider.overrideWith(_FixedPeriod.new),
      ],
      child: MaterialApp(
        shortcuts: shortcuts,
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        supportedLocales: const [Locale('uk', 'UA')],
        locale: const Locale('uk', 'UA'),
        home: Scaffold(body: _Host(state)),
      ),
    ),
  );
  return (state, ScreenHarness(tester).periodField);
}

void main() {
  // One frame holds the pair «Початок — Кінець періоду».
  testWidgets('one frame «Період» shows both ends', (tester) async {
    final (_, field) = await _pump(tester);
    expect(field.label, 'Період *');
    expect(field.text, '01.03.2026 — 31.03.2026');
    expect(field.start.name, 'from');
    expect(field.end.name, 'to');
    expect(field.hasId('field:from'), isTrue);
    expect(field.hasId('field:to'), isTrue);
    expect(field.errorText, isNull);
  });

  testWidgets('a date typed into the start, Enter — the end, a date there', (
    tester,
  ) async {
    final (state, field) = await _pump(tester);
    await field.start.focus();
    await field.start.commitText('150226');
    expect(state.commits.last, ('from', '2026-02-15', true));
    expect(field.screen.focusedFieldName, 'to');
    await field.end.commitText('10.03.2026');
    expect(state.commits.last, ('to', '2026-03-10', true));
    expect(field.text, '15.02.2026 — 10.03.2026');
    // From the end date, Enter moves on out of the frame.
    expect(field.screen.focusedFieldName, isNull);
  });

  // No typed digit is lost: the keys go one by one, Enter between.
  testWidgets('dates typed key by key with Enter between keep every digit', (
    tester,
  ) async {
    final (state, field) = await _pump(tester, values: {});
    await field.start.focus();
    for (final ch in '01022026'.split('')) {
      await field.keys.typeAtCaret(ch, settle: false);
    }
    await field.start.commit();
    for (final ch in '28022026'.split('')) {
      await field.keys.typeAtCaret(ch, settle: false);
    }
    await field.end.commit();
    expect(state.values, {'from': '2026-02-01', 'to': '2026-02-28'});
    expect(field.text, '01.02.2026 — 28.02.2026');
  });

  // Tab moves between the dates as Enter does, and the keys for the end date
  // follow the Tab within the same frame.
  testWidgets('dates typed key by key with Tab between keep every digit', (
    tester,
  ) async {
    final (state, field) = await _pump(tester, values: {});
    await field.start.focus();
    for (final ch in '05012026'.split('')) {
      await field.keys.typeAtCaret(ch, settle: false);
    }
    await field.keys.tab();
    expect(field.screen.focusedFieldName, 'to');
    for (final ch in '200126'.split('')) {
      await field.keys.typeAtCaret(ch, settle: false);
    }
    await field.keys.tab();
    expect(state.values, {'from': '2026-01-05', 'to': '2026-01-20'});
    expect(field.text, '05.01.2026 — 20.01.2026');
    // From the end date, Tab moves on out of the frame.
    expect(field.screen.focusedFieldName, isNull);
  });

  testWidgets('a short period typed into an end sets the whole period', (
    tester,
  ) async {
    final (state, field) = await _pump(tester);
    for (final (typed, from, to, inEnd) in [
      ('03.2026', '2026-03-01', '2026-03-31', false),
      ('1кв2026', '2026-01-01', '2026-03-31', false),
      ('2025', '2025-01-01', '2025-12-31', true),
      ('022028', '2028-02-01', '2028-02-29', true),
      // Four digits are read as a date (20.10); «р» marks them as a year.
      ('2010р', '2010-01-01', '2010-12-31', false),
      ('022028', '2028-02-01', '2028-02-29', true),
    ]) {
      final end = inEnd ? field.end : field.start;
      await end.focus();
      await end.enterText(typed);
      // The beginning of a short period is not an error while it is being
      // typed.
      expect(field.errorText, isNull, reason: typed);
      await end.commit();
      expect(state.values, {'from': from, 'to': to}, reason: typed);
    }
    expect(field.text, '01.02.2028 — 29.02.2028');
  });

  testWidgets('a text that no typing completes is flagged on the frame', (
    tester,
  ) async {
    final (state, field) = await _pump(tester);
    await field.start.focus();
    await field.start.enterText('32');
    expect(field.errorText, 'Формат дати: ДД.ММ.РРРР');
    await field.start.enterText('3');
    expect(field.errorText, isNull);
    expect(state.commits, isEmpty);
  });

  // A short date in the end is completed from the month of the start, not from
  // the working period (February here)
  testWidgets('a short date in the end is of the month of the start', (
    tester,
  ) async {
    final (state, field) = await _pump(tester);
    await field.start.focus();
    await field.start.enterText('10.2026');
    await field.keys.tab();
    expect(state.values, {'from': '2026-10-01', 'to': '2026-10-31'});
    expect(field.screen.focusedFieldName, 'to');
    for (final (typed, to) in [
      ('15', '2026-10-15'),
      ('1512', '2026-12-15'),
      ('15.11', '2026-11-15'),
      // A whole date is that date.
      ('150227', '2027-02-15'),
    ]) {
      await field.end.focus();
      await field.end.enterText(typed);
      await field.end.commit();
      expect(state.values['to'], to, reason: typed);
    }
    // With a start in another year, the end takes that year.
    await field.start.focus();
    await field.start.enterText('01112025');
    await field.start.commit();
    await field.end.focus();
    await field.end.enterText('20');
    await field.end.commit();
    expect(state.values, {'from': '2025-11-01', 'to': '2025-11-20'});
  });

  // Every short form of the end date, and a day that the month does not have,
  // are read from the start date; the working period (February 2026 here) would
  // give different dates and a different year in the message.
  testWidgets('the end: every short form and a day past the month are of '
      'the start', (tester) async {
    final (state, field) = await _pump(tester);
    await field.start.focus();
    await field.start.enterText('10.2025');
    await field.keys.tab();
    for (final (typed, to) in [
      // The working February has no 31st.
      ('31', '2025-10-31'),
      ('1512', '2025-12-15'),
      // A two-digit year takes the century of the start.
      ('151226', '2026-12-15'),
      ('15.11.26', '2026-11-15'),
    ]) {
      await field.end.focus();
      await field.end.enterText(typed);
      await field.end.commit();
      expect(state.values['to'], to, reason: typed);
    }
    // February of a leap year: its 29th
    await field.start.focus();
    await field.start.enterText('02.2028');
    await field.keys.tab();
    await field.end.focus();
    await field.end.enterText('29');
    await field.end.commit();
    expect(state.values, {'from': '2028-02-01', 'to': '2028-02-29'});
    // A day that the start's February does not have: the message names that
    // February, and the end stays.
    await field.start.focus();
    await field.start.enterText('02.2027');
    await field.keys.tab();
    await field.end.focus();
    await field.end.enterText('31');
    await field.end.commit();
    expect(state.values, {'from': '2027-02-01', 'to': '2027-02-28'});
    expect(
      field.screen,
      showsTextContaining('У лютому 2027 немає 31-го числа'),
    );
  });

  testWidgets('the same typed at once: the start, Tab, the day, Tab within '
      'one frame', (tester) async {
    final (state, field) = await _pump(tester, values: {});
    await field.start.focus();
    for (final ch in '10.2026'.split('')) {
      await field.keys.typeAtCaret(ch, settle: false);
    }
    await field.keys.send(LogicalKeyboardKey.tab);
    for (final ch in '15'.split('')) {
      await field.keys.typeAtCaret(ch, settle: false);
    }
    await field.keys.send(LogicalKeyboardKey.tab);
    await field.screen.settle();
    expect(state.values, {'from': '2026-10-01', 'to': '2026-10-15'});
  });

  testWidgets('no start: a short date in the end is of the working period, '
      'as in every date field', (tester) async {
    final (state, field) = await _pump(tester, values: {'to': '2026-03-31'});
    await field.end.focus();
    await field.end.enterText('15');
    await field.end.commit();
    expect(state.values['to'], '2026-02-15');
  });

  // The start must not be as wide as «ДД.ММ.РРРР», which would leave a gap
  // after its date: «01.11.2026 ⎵⎵⎵ — 30.11.2026».
  testWidgets('the dash stands in the middle between the dates', (
    tester,
  ) async {
    final (_, field) = await _pump(tester);
    final gaps = field.dashGaps;
    expect(gaps.before, greaterThan(0));
    expect(gaps.before, closeTo(gaps.after, 1));
    // The end field extends up to the buttons, so a click after the dash lands
    // in it.
    expect(
      field.endRect.right,
      greaterThanOrEqualTo(field.presetsButton.rect.left - DsSpace.lg),
    );
  });

  // On the web the browser's input becomes the field's only a frame or two
  // after a click, so digits typed immediately after a click into an end would
  // all be lost except the first («01022026» → «0»).
  testWidgets('a click into the start and the digits at once: every digit '
      'is in the start (web)', (tester) async {
    refKeepsTypedKeys = true;
    addTearDown(() => refKeepsTypedKeys = kIsWeb);
    final hasFocus = browserTextFieldHasFocus;
    // A text input of the page has the DOM focus: the start's own, which the
    // browser does not type into yet.
    browserTextFieldHasFocus = () => true;
    addTearDown(() => browserTextFieldHasFocus = hasFocus);
    final (_, field) = await _pump(tester);
    TypedWhileLoading.watch();
    await field.end.focus();
    await field.start.tapWithoutSettle();
    await field.keys.typeKeys('1234', settle: false);
    await field.screen.settle();
    expect(field.screen.focusedFieldName, 'from');
    final text = field.start.text;
    expect(text, contains('1234'));
    expect(text.replaceAll(RegExp(r'\D'), '').length, 12, reason: text);
  });

  testWidgets('a start after the end is said under the frame', (tester) async {
    final (_, field) = await _pump(
      tester,
      values: {'from': '2026-03-31', 'to': '2026-03-01'},
    );
    expect(field.errorText, DsPeriodRangeField.startAfterEnd);
  });

  // «Минулий місяць» is one choice in the list (Alt+↓, «▾»)
  testWidgets('Alt+↓ opens the ready periods: «Минулий місяць» in one click', (
    tester,
  ) async {
    final (state, field) = await _pump(tester);
    await field.openPresets();
    expect(field.presetsShown, isTrue);
    // The entry shows only the name; the days are in its hint.
    expect(
      field.menuEntry(PeriodPreset.lastMonth),
      showsText('Минулий місяць'),
    );
    expect(
      field.menuEntry(PeriodPreset.lastMonth),
      hidesTextContaining('01.02.2026'),
    );
    expect(
      field.menuEntry(PeriodPreset.lastMonth),
      showsTooltip('01.02.2026 — 28.02.2026'),
    );
    await field.menuEntry(PeriodPreset.lastMonth).tap();
    expect(field.presetsShown, isFalse);
    expect(state.values, {'from': '2026-02-01', 'to': '2026-02-28'});
    expect(state.commits, [
      ('from', '2026-02-01', true),
      ('to', '2026-02-28', true),
    ]);
  });

  testWidgets('↓ and Enter walk the ready periods with the keys of the web '
      'too, from the current one (ArrowMenu; the arrows of a browser '
      'scroll and walked nothing)', (tester) async {
    final (state, field) = await _pump(tester, shortcuts: webShortcuts);
    await field.openPresets();
    expect(field.presetsShown, isTrue);
    // March is «Цей місяць», the first entry; ↓ moves to «Минулий місяць».
    await field.keys.arrowDown();
    await field.keys.enter();
    expect(field.presetsShown, isFalse);
    expect(state.values, {'from': '2026-02-01', 'to': '2026-02-28'});
  });

  // The entry does not show the days, but a screen reader still reads them,
  // because the hint is in the entry's semantics.
  testWidgets('a screen reader says the days of a ready period', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final (_, field) = await _pump(tester);
    await field.openPresets();
    expect(
      field.screen.semanticsTextOf('action:period-preset-lastMonth'),
      allOf(contains('Минулий місяць'), contains('01.02.2026 — 28.02.2026')),
    );
    semantics.dispose();
  });

  testWidgets('«▾» opens the same list: «Робочий період»', (tester) async {
    final (state, field) = await _pump(tester);
    await field.choosePreset(PeriodPreset.workingPeriod);
    expect(state.values, {'from': '2026-02-01', 'to': '2026-02-28'});
  });

  testWidgets('F4 in an end opens the window of the period', (tester) async {
    final (state, field) = await _pump(tester);
    await field.openWindow();
    final window = field.screen.periodDialog;
    expect(window, isShown);
    expect(window.months, ['Березень 2026', 'Квітень 2026']);
    await window.choosePreset(PeriodPreset.thisQuarter);
    expect(field.screen.periodDialog, isNotShown);
    expect(state.values, {'from': '2026-01-01', 'to': '2026-03-31'});
  });

  testWidgets('the calendar button opens the window too', (tester) async {
    final (state, field) = await _pump(tester);
    await field.calendarButton.tap();
    final window = field.screen.periodDialog;
    await window.clickDay(DateTime(2026, 3, 2));
    await window.clickDay(DateTime(2026, 3, 6));
    await window.apply();
    expect(state.values, {'from': '2026-03-02', 'to': '2026-03-06'});
  });

  testWidgets('read-only: no buttons, the ends cannot be typed into', (
    tester,
  ) async {
    await initializeDateFormatting('uk_UA');
    await tester.pumpWidget(
      ProviderScope(
        overrides: [rpcProvider.overrideWithValue(standardRpc())],
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 360,
              child: DsPeriodRangeField(
                from: _from,
                to: _to,
                fromValue: '2026-03-01',
                toValue: '2026-03-31',
                readOnly: true,
                onChanged: (_, _, {required commit}) {},
              ),
            ),
          ),
        ),
      ),
    );
    final field = ScreenHarness(tester).periodField;
    expect(field.buttons, isEmpty);
    expect(field.start.isReadOnly, isTrue);
    expect(field.end.isReadOnly, isTrue);
    await field.start.focus();
    await field.keys.alt(LogicalKeyboardKey.arrowDown);
    expect(field.presetsShown, isFalse);
  });
}
