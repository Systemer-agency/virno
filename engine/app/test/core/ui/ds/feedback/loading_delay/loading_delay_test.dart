// Tests `DsLoadingDelay` («Поріг завантаження»): a loading indicator is visible
// only after `DsDuration.loadingDelay`. Until then the area keeps its size,
// nothing is painted, no animation requests frames and a screen reader hears
// nothing; the threshold applies with system animations off too.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

const _sign = Key('sign');

Future<void> _pump(WidgetTester tester, {bool noAnimations = false}) =>
    tester.pumpWidget(
      MaterialApp(
        theme: AppTheme.of(),
        home: MediaQuery(
          data: MediaQueryData(disableAnimations: noAnimations),
          child: const Scaffold(
            body: Align(
              alignment: Alignment.topLeft,
              child: DsLoadingDelay(
                child: Column(
                  key: _sign,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    DsSpinner(size: DsSize.iconXl),
                    Text('Чекайте'),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );

DsLoadingDelayHarness _delay(WidgetTester tester) =>
    ScreenHarness(tester).first(DsLoadingDelayHarness.kind);

void main() {
  test('the threshold lies between 300 and 400 ms', () {
    expect(DsDuration.loadingDelay.inMilliseconds, inInclusiveRange(300, 400));
  });

  testWidgets('before the threshold nothing is painted and nothing asks '
      'for frames; the place keeps the size of the sign', (tester) async {
    await _pump(tester);
    final d = _delay(tester);
    final hidden = d.size;
    expect(hidden.height, greaterThan(DsSize.iconXl));
    // In no frame of a quick response (50 ms) does the indicator appear.
    for (var t = 0; t < 50; t += 10) {
      expect(d.isShown, isFalse);
      expect(d.isPainted, isFalse);
      expect(d.animates, isFalse);
      await tester.pump(const Duration(milliseconds: 10));
    }
    await tester.pump(
      DsDuration.loadingDelay - const Duration(milliseconds: 51),
    );
    expect(d.isShown, isFalse);
    await tester.pump(const Duration(milliseconds: 1));
    expect(d.isShown, isTrue);
    expect(d.isPainted, isTrue);
    expect(d.animates, isTrue);
    expect(d.size, hidden);
  });

  testWidgets('a long wait (1 s): the sign is there past the threshold and '
      'stays', (tester) async {
    await _pump(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(_delay(tester).isShown, isTrue);
    expect(_delay(tester).isPainted, isTrue);
  });

  testWidgets('with the animations of the system off the threshold holds '
      'too', (tester) async {
    await _pump(tester, noAnimations: true);
    await tester.pump(const Duration(milliseconds: 50));
    expect(_delay(tester).isShown, isFalse);
    await tester.pump(DsDuration.loadingDelay);
    expect(_delay(tester).isShown, isTrue);
  });

  testWidgets('gone before the threshold, it leaves no timer behind', (
    tester,
  ) async {
    await _pump(tester);
    await tester.pumpWidget(const SizedBox());
    // A pending timer would fail the test at its end.
    await tester.pump(DsDuration.loadingDelay);
  });
}
