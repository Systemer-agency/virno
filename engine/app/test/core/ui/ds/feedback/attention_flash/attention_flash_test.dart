// Tests `DsAttentionFlash` («Рух»): a new pulse flashes the place once, holds
// while the scroll brings it into view, then fades out. The place keeps its
// size and takes taps immediately; with system animations off there is no
// flash.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

Future<void> _pump(
  WidgetTester tester,
  int pulse, {
  bool noAnimations = false,
  VoidCallback? onTap,
}) => tester.pumpWidget(
  MaterialApp(
    theme: AppTheme.of(),
    home: MediaQuery(
      data: MediaQueryData(disableAnimations: noAnimations),
      child: Scaffold(
        body: Center(
          child: DsAttentionFlash(
            pulse: pulse,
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

DsAttentionFlashHarness _flash(WidgetTester tester) =>
    ScreenHarness(tester).first(DsAttentionFlashHarness.kind);

void main() {
  testWidgets('the first build shows nothing; a new pulse flashes once, '
      'holds while the scroll comes and fades out', (tester) async {
    await _pump(tester, 0);
    expect(_flash(tester).isLit, isFalse);
    await _pump(tester, 1);
    await tester.pump();
    // The flash comes on quickly.
    await tester.pump(DsDuration.highlightIn);
    expect(_flash(tester).strength, 1);
    // Still at full when the smooth scroll has brought the place in.
    await tester.pump(DsDuration.scroll);
    expect(_flash(tester).strength, 1);
    // fading
    await tester.pump(
      DsDuration.highlightHold -
          DsDuration.scroll +
          DsDuration.highlightFade * 0.5,
    );
    final fading = _flash(tester).strength;
    expect(fading, inExclusiveRange(0, 1));
    await tester.pump(DsDuration.highlightFade);
    expect(_flash(tester).isLit, isFalse);
    // The same pulse again does nothing.
    await _pump(tester, 1);
    await tester.pump();
    expect(_flash(tester).isLit, isFalse);
    // the next one: again
    await _pump(tester, 2);
    await tester.pump();
    await tester.pump(DsDuration.highlightIn);
    expect(_flash(tester).isLit, isTrue);
    await tester.pumpAndSettle();
    expect(_flash(tester).isLit, isFalse);
  });

  testWidgets('the place keeps its size, its state and the keyboard, and '
      'takes a tap while it flashes', (tester) async {
    var taps = 0;
    await _pump(tester, 0, onTap: () => taps++);
    final place = ScreenHarness(tester)
        .byKey(ButtonHarness.kind, const Key('place'));
    final size = place.size;
    await place.focus();
    await _pump(tester, 1, onTap: () => taps++);
    await tester.pump();
    expect(place.size, size);
    expect(place.hasFocus, isTrue);
    await place.tapWithoutSettle();
    expect(taps, 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a new pulse while it fades (a quick second «Провести») plays '
      'the flash from the start and it still goes out; a place gone while '
      'it flashes leaves no ticker', (tester) async {
    final whole =
        DsDuration.highlightIn +
        DsDuration.highlightHold +
        DsDuration.highlightFade;
    await _pump(tester, 0);
    await _pump(tester, 1);
    await tester.pump();
    await tester.pump(
      DsDuration.highlightIn +
          DsDuration.highlightHold +
          DsDuration.highlightFade * 0.5,
    );
    expect(_flash(tester).strength, inExclusiveRange(0, 1));
    await _pump(tester, 2);
    await tester.pump();
    await tester.pump(DsDuration.highlightIn);
    // At full again, not where the first one was fading.
    expect(_flash(tester).strength, 1);
    await tester.pump(whole - DsDuration.highlightIn);
    expect(_flash(tester).isLit, isFalse);
    // Nothing stays lit.
    await tester.pump(whole);
    expect(_flash(tester).isLit, isFalse);

    await _pump(tester, 3);
    await tester.pump();
    await tester.pump(DsDuration.highlightIn);
    expect(_flash(tester).isLit, isTrue);
    // The form closes mid-flash: the controller is disposed with it.
    await tester.pumpWidget(const SizedBox());
    await tester.pump(whole);
  });

  testWidgets('with the animations of the system off there is no flash', (
    tester,
  ) async {
    await _pump(tester, 0, noAnimations: true);
    await _pump(tester, 1, noAnimations: true);
    await tester.pump();
    expect(_flash(tester).isLit, isFalse);
  });
}
