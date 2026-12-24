// Tests `DsEnter`: a block of a page becomes visible and rises into its place
// when it is first shown, the blocks one after another; it takes taps from the
// first frame and moves only once. A block on a route that is itself coming in
// does not move a second time, and with system animations off nothing moves.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

Widget _app(Widget body, {bool noAnimations = false}) => MaterialApp(
  theme: AppTheme.of(),
  home: MediaQuery(
    data: MediaQueryData(disableAnimations: noAnimations),
    child: Scaffold(body: body),
  ),
);

List<DsEnterHarness> _blocks(WidgetTester tester) =>
    ScreenHarness(tester).all(DsEnterHarness.kind);

void main() {
  testWidgets('a block comes in once and takes taps from the first frame', (
    tester,
  ) async {
    var taps = 0;
    Widget page(String text) => _app(
      Align(
        alignment: Alignment.topLeft,
        child: DsEnter(
          child: TextButton(onPressed: () => taps++, child: Text(text)),
        ),
      ),
    );
    await tester.pumpWidget(page('перший'));
    final block = _blocks(tester).single;
    expect(block.presence, 0);
    expect(block.rise, DsMotion.blockRise);
    await tester.tapAt(block.rect.center);
    expect(taps, 1);

    await tester.pump(DsDuration.blockIn ~/ 4);
    expect(block.presence, inExclusiveRange(0, 1));
    expect(block.rise, inExclusiveRange(0, DsMotion.blockRise));
    expect(block.isComposited, isTrue);

    await tester.pump(DsDuration.blockIn);
    expect(block.presence, 1);
    expect(block.rise, 0);
    expect(block.isMoving, isFalse);
    // No layer of its own is left behind.
    expect(block.isComposited, isFalse);

    // New data in the same block is simply shown.
    await tester.pumpWidget(page('другий'));
    await tester.pump();
    expect(block.isMoving, isFalse);
    expect(block.presence, 1);
  });

  testWidgets('the blocks of a page start one after another, and the whole '
      'page is in within the time of a page', (tester) async {
    await tester.pumpWidget(
      _app(
        Column(
          children: [
            for (var i = 0; i < 9; i++)
              DsEnter(index: i, child: const SizedBox(height: 10, width: 10)),
          ],
        ),
      ),
    );
    await tester.pump(DsDuration.blockIn - DsDuration.blockStep);
    final blocks = _blocks(tester);
    for (var i = 1; i <= DsMotion.blockSteps; i++) {
      expect(
        blocks[i].presence,
        lessThan(blocks[i - 1].presence),
        reason: '$i',
      );
    }
    // The blocks far down the page start together with the last step.
    expect(blocks.last.presence, blocks[DsMotion.blockSteps].presence);
    await tester.pump(DsDuration.blockStep * (DsMotion.blockSteps + 1));
    expect(blocks.every((b) => b.presence == 1), isTrue);
  });

  testWidgets('with system animations off a block is simply there', (
    tester,
  ) async {
    await tester.pumpWidget(
      _app(const DsEnter(child: Text('блок')), noAnimations: true),
    );
    expect(_blocks(tester).single.presence, 1);
    expect(_blocks(tester).single.isMoving, isFalse);
  });

  testWidgets('a block on a route that slides in does not move twice', (
    tester,
  ) async {
    final navigator = GlobalKey<NavigatorState>();
    await tester.pumpWidget(
      MaterialApp(
        theme: AppTheme.of(),
        navigatorKey: navigator,
        home: const Scaffold(),
      ),
    );
    navigator.currentState!.push(
      MaterialPageRoute<void>(
        builder: (_) => const Scaffold(body: DsEnter(child: Text('блок'))),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 20));
    expect(_blocks(tester).single.presence, 1);
    expect(_blocks(tester).single.isMoving, isFalse);
    await tester.pumpAndSettle();
  });
}
