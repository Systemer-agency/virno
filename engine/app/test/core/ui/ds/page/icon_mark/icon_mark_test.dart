import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('ink without a block, or the pale fill of a status', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          IconMark(DsIcons.lock),
          IconMark(DsIcons.error, tone: StatusTone.error),
        ],
      ),
    );
    final [plain, error] = screen.all(IconMarkHarness.kind);
    final scheme = plain.colorScheme;
    expect(plain.icon, DsIcons.lock);
    expect(plain.fill, isNull);
    expect(plain.ink, scheme.onSurface);
    expect(error.fill, scheme.toneContainer(StatusTone.error));
    expect(error.ink, scheme.onToneContainer(StatusTone.error));
    expect(error.radius, DsShape.of(error.element).radiusMark);
  });

  testWidgets('a mark is as large as it is told', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          IconMark(DsIcons.lock),
          IconMark(DsIcons.searchOff, size: DsSize.iconMarkLg),
          IconMark(DsIcons.error, tone: StatusTone.error),
        ],
      ),
    );
    final [small, large, toned] = screen.all(IconMarkHarness.kind);
    expect(small.size, const Size.square(DsSize.iconMark));
    expect(large.size, const Size.square(DsSize.iconMarkLg));
    expect(toned.size, const Size.square(DsSize.iconMark));
  });
}
