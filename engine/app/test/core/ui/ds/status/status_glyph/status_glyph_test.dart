// Tests `StatusGlyph`: «done» is the green check mark, written when a state on
// screen becomes done; every other state is its icon in its colour.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  Future<StatusGlyphHarness> pump(WidgetTester tester, IconData icon) async =>
      (await pumpComponent(
        tester,
        StatusGlyph(icon, color: const Color(0xFF6B4300)),
        settle: false,
      )).first(StatusGlyphHarness.kind);

  testWidgets('a state is its icon in its colour', (tester) async {
    final glyph = await pump(tester, DsIcons.hourglass);
    expect(glyph.check, isNull);
    expect(glyph.icon?.icon, DsIcons.hourglass);
    expect(glyph.icon?.color, const Color(0xFF6B4300));
    expect(glyph.icon?.size, DsStatus.icon);
  });

  testWidgets('«done» is the green check mark, never the colour of the state', (
    tester,
  ) async {
    final glyph = await pump(tester, DsIcons.check);
    expect(glyph.icon, isNull);
    expect(glyph.check!.color, DsColors.virno.check);
    // It was done when the screen opened: nothing moves.
    expect(glyph.check!.written, 1);
    expect(tester.hasRunningAnimations, isFalse);
  });

  testWidgets('a state that becomes done writes its mark, and the place stays '
      'as wide', (tester) async {
    final glyph = await pump(tester, DsIcons.hourglass);
    final place = glyph.rect;
    await pump(tester, DsIcons.check);
    expect(glyph.check!.written, 0);
    await tester.pumpAndSettle();
    expect(glyph.check!.written, 1);
    expect(glyph.rect, place);
  });
}
