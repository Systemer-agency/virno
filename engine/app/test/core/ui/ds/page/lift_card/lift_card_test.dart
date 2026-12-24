import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('a card that opens something rises under the mouse; it is '
      'pressed anywhere', (tester) async {
    var opened = 0;
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 240,
        height: 120,
        child: LiftCard(
          onTap: () => opened++,
          child: const Align(
            alignment: Alignment.topLeft,
            child: Text('Продаж'),
          ),
        ),
      ),
    );
    final card = screen.first(LiftCardHarness.kind);
    final rest = (card.elevation, card.edge);
    expect(card.isRaised, isFalse);
    await card.hover();
    expect(card.isRaised, isTrue);
    expect(card.elevation, greaterThanOrEqualTo(rest.$1));
    expect(card.edge, isNot(rest.$2));
    await card.tap();
    expect(opened, 1);
  });

  testWidgets('a card that opens nothing lies still', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(width: 240, child: LiftCard(child: Text('Продаж'))),
    );
    final card = screen.first(LiftCardHarness.kind);
    await card.hover();
    expect(card.isRaised, isFalse);
  });

  testWidgets('the chosen card has an edge of the accent, twice as wide', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 240,
        child: Column(
          children: [
            LiftCard(onTap: () {}, isSelected: true, child: const Text('a')),
            LiftCard(onTap: () {}, child: const Text('b')),
          ],
        ),
      ),
    );
    final [chosen, other] = screen.all(LiftCardHarness.kind);
    expect(chosen.edge, chosen.colorScheme.primary);
    expect(chosen.edgeWidth, 2 * other.edgeWidth);
  });
}
