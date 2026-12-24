import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

/// [child] as with the system animations off.
Widget _still(Widget child) => MediaQuery(
  data: const MediaQueryData(disableAnimations: true),
  child: child,
);

void main() {
  testWidgets('it draws itself to the share that is done and moves to a new '
      'one', (tester) async {
    Widget ring(int done) =>
        ProgressRing(done: done, total: 12, child: Text('$done/12'));
    final screen = await pumpComponent(tester, ring(3), settle: false);
    final harness = screen.first(ProgressRingHarness.kind);
    expect(harness, showsText('3/12'));
    expect(harness.share, 0.25);
    expect(harness.drawnShare, 0);
    await tester.pump(DsDuration.draw ~/ 2);
    expect(harness.drawnShare, inExclusiveRange(0, 0.25));
    await tester.pumpAndSettle();
    expect(harness.drawnShare, 0.25);

    await pumpComponent(tester, ring(6), settle: false);
    await tester.pump(DsDuration.draw ~/ 2);
    expect(harness.drawnShare, inExclusiveRange(0.25, 0.5));
    await tester.pumpAndSettle();
    expect(harness.drawnShare, 0.5);
  });

  testWidgets('system animations off: the share is there at once', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      _still(const ProgressRing(done: 9, total: 12, child: Text('9/12'))),
      settle: false,
    );
    expect(screen.first(ProgressRingHarness.kind).drawnShare, 0.75);
  });

  testWidgets('an empty whole is an empty ring; more than the whole is a full '
      'one', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          ProgressRing(done: 0, total: 0, child: Text('0')),
          ProgressRing(done: 13, total: 12, child: Text('13')),
        ],
      ),
    );
    final [empty, full] = screen.all(ProgressRingHarness.kind);
    expect(empty.share, 0);
    expect(full.share, 1);
  });
}
