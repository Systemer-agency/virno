// Tests the motion tokens (smooth, not fast): a motion takes no time when the
// system asks for no animations, an element's exit is shorter than its
// entrance, and the curves start at 0 and end at 1 in either direction.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

/// What [DsMotion] answers under a system that does or does not ask for no
/// animations.
Future<(bool, Duration)> _motion(
  WidgetTester tester, {
  required bool disableAnimations,
}) async {
  late (bool, Duration) seen;
  await tester.pumpWidget(
    MediaQuery(
      data: MediaQueryData(disableAnimations: disableAnimations),
      child: Builder(
        builder: (context) {
          seen = (
            DsMotion.reduced(context),
            DsMotion.of(context, DsDuration.expand),
          );
          return const SizedBox.shrink();
        },
      ),
    ),
  );
  return seen;
}

void main() {
  testWidgets('a motion takes its token, and no time when the system asks '
      'for no animations', (tester) async {
    expect(await _motion(tester, disableAnimations: false), (
      false,
      DsDuration.expand,
    ));
    expect(await _motion(tester, disableAnimations: true), (
      true,
      Duration.zero,
    ));
  });

  test('smooth, not fast: the motions stand on the medium durations of '
      'Material 3 and what leaves is shorter than what comes in', () {
    const pairs = [
      (DsDuration.pageOpen, DsDuration.pageClose),
      (DsDuration.expand, DsDuration.collapse),
      (DsDuration.itemIn, DsDuration.itemOut),
      (DsDuration.dialogOpen, DsDuration.dialogClose),
      (DsDuration.sheetOpen, DsDuration.sheetClose),
      (DsDuration.bannerIn, DsDuration.bannerOut),
    ];
    for (final (open, close) in pairs) {
      expect(close, lessThan(open));
      expect(close.inMilliseconds, greaterThanOrEqualTo(200));
      expect(open.inMilliseconds, lessThanOrEqualTo(400));
    }
    for (final d in [DsDuration.scroll, DsDuration.tab, DsDuration.dataIn]) {
      expect(d.inMilliseconds, inInclusiveRange(250, 400));
    }
    // The «just changed» mark appears immediately and fades slowly.
    expect(DsDuration.highlightIn, lessThan(DsDuration.highlightFade));
    // The suggestions under a field follow the typing closer than a search.
    expect(DsDuration.suggestDebounce, lessThan(DsDuration.searchDebounce));
  });

  test('every curve runs from 0 to 1, a page starts gently', () {
    for (final curve in [
      DsMotion.standard,
      DsMotion.enter,
      DsMotion.exit,
      DsMotion.exitReverse,
      DsMotion.pageCurve,
      DsMotion.pageReverseCurve,
    ]) {
      expect(curve.transform(0), closeTo(0, 1e-6));
      expect(curve.transform(1), closeTo(1, 1e-6));
    }
    // One frame of 60 Hz into a page coming in: under 5 % of the way.
    final frame = 16.667 / DsDuration.pageOpen.inMilliseconds;
    expect(DsMotion.pageCurve.transform(frame), lessThan(0.05));
    // Going back runs the animation from 1 to 0: one frame in, the page has
    // also covered under 5 % of the way (the curve mirrored in time).
    final back = 16.667 / DsDuration.pageClose.inMilliseconds;
    expect(1 - DsMotion.pageReverseCurve.transform(1 - back), lessThan(0.05));
    // The exit curve for a reverse run gives the same motion in time as [exit].
    for (final t in [0.1, 0.3, 0.5, 0.7, 0.9]) {
      expect(
        1 - DsMotion.exitReverse.transform(1 - t),
        closeTo(DsMotion.exit.transform(t), 1e-6),
      );
    }
  });
}
