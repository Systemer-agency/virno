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
  testWidgets('the blocks of a page come in one after another and stand in '
      'their places', (tester) async {
    final screen = await pumpComponent(
      tester,
      Column(
        children: dsEntrances(const [
          SizedBox(height: 40, child: Text('Каса')),
          SizedBox(height: 40, child: Text('Банк')),
          SizedBox(height: 40, child: Text('Борг')),
        ], from: 1),
      ),
      settle: false,
    );
    final blocks = screen.all(DsEntranceHarness.kind);
    expect([for (final b in blocks) b.order], [1, 2, 3]);
    expect(blocks.first.rise, DsMotion.entranceRise);
    expect(blocks.first.opacity, 0);

    await tester.pump(DsDuration.entranceStep + DsDuration.entrance ~/ 2);
    expect(blocks.first.progress, greaterThan(blocks[1].progress));
    expect(blocks[1].progress, greaterThan(blocks[2].progress));

    await tester.pumpAndSettle();
    for (final b in blocks) {
      expect(b.isMoving, isFalse);
      expect(b.rise, 0);
      expect(b.opacity, 1);
    }
  });

  testWidgets('a block takes the press from its first frame', (tester) async {
    var pressed = 0;
    final screen = await pumpComponent(
      tester,
      DsEntrance(
        order: 5,
        child: TextButton(
          onPressed: () => pressed++,
          child: const Text('Відкрити'),
        ),
      ),
      settle: false,
    );
    final block = screen.first(DsEntranceHarness.kind);
    expect(block.isMoving, isTrue);
    await block.tapWithoutSettle();
    expect(pressed, 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a long page is not kept back: from the eighth block on they '
      'come together', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Column(
        children: [
          DsEntrance(order: DsEntrance.lastOrder, child: Text('8')),
          DsEntrance(order: 30, child: Text('31')),
        ],
      ),
      settle: false,
    );
    await tester.pump(
      DsDuration.entranceStep * DsEntrance.lastOrder + DsDuration.entrance ~/ 2,
    );
    final blocks = screen.all(DsEntranceHarness.kind);
    expect(blocks[1].progress, blocks[0].progress);
    await tester.pumpAndSettle();
  });

  testWidgets('system animations off: in its place at once', (tester) async {
    final screen = await pumpComponent(
      tester,
      _still(const DsEntrance(order: 3, child: Text('Каса'))),
      settle: false,
    );
    final block = screen.first(DsEntranceHarness.kind);
    expect(block.isMoving, isFalse);
    expect(block.rise, 0);
    expect(block.opacity, 1);
  });
}
