import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the accent of the theme, or the pale fill of a status', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          IconMark(Icons.lock_outline),
          IconMark(Icons.error_outline, tone: StatusTone.error),
        ],
      ),
    );
    final [plain, error] = screen.all(IconMarkHarness.kind);
    final scheme = plain.colorScheme;
    expect(plain.icon, Icons.lock_outline);
    expect(plain.fill, scheme.secondaryContainer);
    expect(plain.ink, scheme.onSecondaryContainer);
    expect(error.fill, scheme.toneContainer(StatusTone.error));
    expect(error.ink, scheme.onToneContainer(StatusTone.error));
  });

  testWidgets('a large mark is as round as a card', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          IconMark(Icons.lock_outline),
          IconMark(Icons.search_off, size: DsSize.iconMarkLg),
        ],
      ),
    );
    final [small, large] = screen.all(IconMarkHarness.kind);
    expect(small.size, const Size.square(DsSize.iconMark));
    expect(large.size, const Size.square(DsSize.iconMarkLg));
    expect(large.radius, DsShape.of(large.element).radiusCard);
    expect(small.radius, lessThanOrEqualTo(large.radius));
  });
}
