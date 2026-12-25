import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/app_fonts.dart';
import '../../gallery_harness.dart';

void main() {
  // The width of a cap is that of its letters.
  setUpAll(loadAppFonts);

  testWidgets('one digit is a square cap, a longer key a wider one; the '
      'measured width is the drawn one', (tester) async {
    final screen = await pumpComponent(
      tester,
      const Row(children: [KeyCap('1'), KeyCap('Ctrl+Shift+K')]),
    );
    final [digit, combination] = screen.all(KeyCapHarness.kind);
    expect(digit.label, '1');
    expect(digit.size.width, DsWorkspace.keyCap);
    expect(combination.size.width, greaterThan(DsWorkspace.keyCap));
    for (final cap in [digit, combination]) {
      expect(
        KeyCap.widthOf(cap.element, cap.label),
        closeTo(cap.size.width, 0.5),
      );
    }
  });

  testWidgets('its letters are the muted text of the surface, or the given '
      'colour', (tester) async {
    const white = Color(0xFFFFFFFF);
    final screen = await pumpComponent(
      tester,
      const Row(
        children: [
          KeyCap('1'),
          KeyCap('2', color: white),
        ],
      ),
    );
    final [plain, coloured] = screen.all(KeyCapHarness.kind);
    expect(plain.ink, plain.colorScheme.onSurfaceVariant);
    expect(coloured.ink, white);
  });
}
