import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  for (final variant in [AppThemeVariant.virno, AppThemeVariant.treasury]) {
    testWidgets('${variant.name}: a card at rest has a line only where the '
        'theme draws one', (tester) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 240,
          child: LiftCard(onTap: () {}, child: const Text('Продаж')),
        ),
        theme: AppTheme.of(variant),
      );
      final card = screen.first(LiftCardHarness.kind);
      final outlined = variant.spec.shape.outlined;
      expect(card.edgeWidth, outlined ? DsLine.rule : 0);
      if (outlined) expect(card.edge, card.colorScheme.outlineVariant);
    });
  }

  testWidgets('the edge of a card that opens something turns to ink under '
      'the mouse; it is pressed anywhere', (tester) async {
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
    final scheme = card.colorScheme;
    expect(card.edgeWidth, 0);
    expect(card.isRaised, isFalse);
    await card.hover();
    expect(card.isRaised, isTrue);
    expect(card.edge, scheme.onSurface);
    expect(card.edgeWidth, DsLine.rule);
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

  testWidgets('the chosen card has an edge of ink, two pixels wide', (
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
    expect(chosen.edge, chosen.colorScheme.onSurface);
    expect(chosen.edgeWidth, DsLine.block);
    expect(other.edgeWidth, 0);
  });
}
