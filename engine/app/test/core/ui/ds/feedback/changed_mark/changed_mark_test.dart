// Tests `DsChangedMark` («Позначка зміни»): the steady mark over a field that a
// module filled in on an open form. It comes on quickly, stays while requested
// (it does not fade like the flash) and leaves slowly; the field keeps its
// size, its focus and its taps; with system animations off the mark appears and
// disappears immediately.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import 'changed_mark_harness.dart';

Future<void> _pump(
  WidgetTester tester,
  bool marked, {
  bool noAnimations = false,
  VoidCallback? onTap,
}) => tester.pumpWidget(
  MaterialApp(
    theme: AppTheme.of(),
    home: MediaQuery(
      data: MediaQueryData(disableAnimations: noAnimations),
      child: Scaffold(
        body: Center(
          child: DsChangedMark(
            marked: marked,
            child: SizedBox(
              width: 200,
              height: 32,
              child: TextButton(
                key: const Key('place'),
                onPressed: onTap,
                child: const Text('Місце'),
              ),
            ),
          ),
        ),
      ),
    ),
  ),
);

DsChangedMarkHarness _mark(WidgetTester tester) =>
    ScreenHarness(tester).first(DsChangedMarkHarness.kind);

void main() {
  testWidgets('unmarked shows nothing; marked comes on and holds long after '
      'a flash would have gone; unmarked goes out slowly', (tester) async {
    await _pump(tester, false);
    expect(_mark(tester).strength, 0);
    await _pump(tester, true);
    await tester.pump(DsDuration.highlightIn);
    expect(_mark(tester).strength, 1);
    await tester.pump(DsDuration.highlightHold + DsDuration.highlightFade * 4);
    expect(_mark(tester).strength, 1);
    expect(_mark(tester).isMarked, isTrue);
    await _pump(tester, false);
    await tester.pump(DsDuration.highlightFade * 0.5);
    expect(_mark(tester).strength, inExclusiveRange(0, 1));
    await tester.pump(DsDuration.highlightFade);
    expect(_mark(tester).strength, 0);
  });

  testWidgets('a field marked from the start is marked at once', (
    tester,
  ) async {
    await _pump(tester, true);
    expect(_mark(tester).strength, 1);
  });

  testWidgets('with the animations of the system off the mark comes and '
      'goes at once', (tester) async {
    await _pump(tester, false, noAnimations: true);
    await _pump(tester, true, noAnimations: true);
    await tester.pump();
    expect(_mark(tester).strength, 1);
    await _pump(tester, false, noAnimations: true);
    await tester.pump();
    expect(_mark(tester).strength, 0);
  });

  testWidgets('the field keeps its size and focus and takes a tap while it '
      'is marked', (tester) async {
    var taps = 0;
    await _pump(tester, false, onTap: () => taps++);
    final place = ScreenHarness(tester)
        .byKey(ButtonHarness.kind, const Key('place'));
    final size = place.size;
    await place.focus();
    await _pump(tester, true, onTap: () => taps++);
    await tester.pump();
    expect(place.size, size);
    expect(place.hasFocus, isTrue);
    await place.tapWithoutSettle();
    expect(taps, 1);
    await tester.pumpAndSettle();
  });
}
