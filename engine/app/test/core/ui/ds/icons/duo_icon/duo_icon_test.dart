// Tests `DuoIcon`: a place of the program shows the light under the line, in two
// colours; an icon without a body, and a glyph of another font, their line alone.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the light under the line, each in its colour', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          DuoIcon(DsIcons.bank, size: 20),
          DuoIcon(
            DsIcons.bank,
            size: 22,
            color: Color(0xFFFFFFFF),
            light: Color(0xFF3F7A55),
          ),
        ],
      ),
    );
    final [onSheet, onPanel] = screen.all(DuoIconHarness.kind);
    expect(onSheet.light!.icon, DsIcons.lightOf(DsIcons.bank));
    expect(onSheet.light!.color, DsColors.of(onSheet.element).iconLight);
    expect(onSheet.line.icon, DsIcons.bank);
    expect(onSheet.line.color, onSheet.colorScheme.onSurface);
    expect({for (final l in onSheet.layers) l.size}, {20});
    expect(onPanel.light!.color, const Color(0xFF3F7A55));
    expect(onPanel.line.color, const Color(0xFFFFFFFF));
    expect(onPanel.size, const Size.square(22));
  });

  testWidgets('an icon without a body is its line alone', (tester) async {
    expect(DsIcons.lightOf(DsIcons.close), isNull);
    // A glyph of another font with the code of ours has no light of ours.
    // ignore: non_const_argument_for_const_parameter
    expect(DsIcons.lightOf(IconData(DsIcons.bank.codePoint)), isNull);
    final screen = await pumpComponent(
      tester,
      const DuoIcon(DsIcons.close, size: 20),
    );
    final icon = screen.first(DuoIconHarness.kind);
    expect(icon.light, isNull);
    expect(icon.line.icon, DsIcons.close);
  });
}
