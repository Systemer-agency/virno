import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/nav_highlight/nav_highlight.dart';

import '../../../harness_core/harness.dart';
import 'nav_highlight_harness.dart';

const _inset = EdgeInsets.symmetric(horizontal: 8, vertical: 1);

Future<NavHighlightHarness> _pump(
  WidgetTester tester, {
  required int? selected,
  bool still = false,
}) async {
  await tester.pumpWidget(
    MediaQuery(
      data: MediaQueryData(disableAnimations: still),
      child: Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 200,
            child: NavHighlight(
              selected: selected,
              mark: selected == null
                  ? null
                  : const NavMark(fill: Color(0xFFC8B6F6), radius: 12),
              inset: _inset,
              children: [
                for (var i = 0; i < 4; i++) const SizedBox(height: 36),
              ],
            ),
          ),
        ),
      ),
    ),
  );
  return ScreenHarness(tester).first(NavHighlightHarness.kind);
}

void main() {
  testWidgets('the mark is under the selected entry from the first frame and '
      'slides to another one, passing between them', (tester) async {
    var nav = await _pump(tester, selected: 0);
    expect(nav.drawnRect, const Rect.fromLTWH(8, 1, 184, 34));
    expect(nav.isMoving, isFalse);

    nav = await _pump(tester, selected: 2);
    expect(nav.isMoving, isTrue);
    await tester.pump(DsDuration.navSelect ~/ 4);
    final way = nav.drawnRect!;
    expect(way.top, greaterThan(nav.rectOf(0).top));
    expect(way.top, lessThan(nav.rectOf(2).top));

    await tester.pumpAndSettle();
    expect(nav.drawnRect, nav.rectOf(2));
    expect(nav.isMoving, isFalse);
  });

  testWidgets('a section chosen while the mark is on its way: it goes on from '
      'where it is', (tester) async {
    await _pump(tester, selected: 0);
    var nav = await _pump(tester, selected: 3);
    await tester.pump(DsDuration.navSelect ~/ 4);
    final way = nav.drawnRect!;
    nav = await _pump(tester, selected: 1);
    expect(nav.drawnRect!.top, closeTo(way.top, 0.5));
    await tester.pumpAndSettle();
    expect(nav.drawnRect, nav.rectOf(1));
  });

  testWidgets('system animations off: the mark is in its place at once', (
    tester,
  ) async {
    await _pump(tester, selected: 0, still: true);
    final nav = await _pump(tester, selected: 3, still: true);
    expect(nav.isMoving, isFalse);
    expect(nav.drawnRect, nav.rectOf(3));
  });

  testWidgets('no section is selected: no mark', (tester) async {
    final nav = await _pump(tester, selected: null);
    expect(nav.drawnRect, isNull);
  });
}
