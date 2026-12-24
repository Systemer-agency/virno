import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('it is painted as the side menu, and its words have the colours '
      'of the menu', (tester) async {
    final screen = await pumpComponent(
      tester,
      Builder(
        builder: (context) => AccentCard(
          child: Column(
            children: [
              const Text('Грошові кошти'),
              Text(
                '1 000,00',
                style: TextStyle(color: AccentCard.figureOf(context)),
              ),
            ],
          ),
        ),
      ),
    );
    final card = screen.first(AccentCardHarness.kind);
    final colors = DsColors.of(card.element);
    expect(card.surface, colors.navSurface);
    expect(card.inkOf('Грошові кошти'), colors.navForeground);
    expect(card.inkOf('1 000,00'), colors.navBrand);
  });
}
