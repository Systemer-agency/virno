// The page is a sheet lying in the frame of the menu: beside the panel its left
// corners are eased and the frame shows through them; on a phone, where nothing
// stands beside it, it fills the window. A section of the menu is a place, so its
// icon has both layers, in the colours of the panel.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('beside the menu the page is a sheet with eased left corners', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
    );
    final sheet = app.shell.pageSheet;
    final colors = DsColors.of(app.shell.element);
    expect(sheet.color, colors.page);
    expect(sheet.clipBehavior, Clip.antiAlias);
    expect(
      sheet.borderRadius,
      const BorderRadius.horizontal(left: Radius.circular(DsRadius.page)),
    );
    // What shows through the corner is the frame.
    expect(app.shell.frameColor, colors.navBackground);
  });

  testWidgets('on a phone the page fills the window', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(390, 844),
    );
    expect(app.shell.pageSheet.borderRadius, isNull);
    expect(app.shell.pageRect.width, 390);
  });

  testWidgets('the icons of the sections have their light, the chosen one that '
      'of its tile', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
    );
    DuoIconHarness iconOf(String code) =>
        app.shell.section(code).first(DuoIconHarness.kind);
    final colors = DsColors.of(app.shell.element);
    expect(iconOf('sales').light!.color, colors.navIconLight);
    expect(iconOf('sales').line.color, colors.navForeground);
    await app.shell.openSection('sales');
    expect(iconOf('sales').light!.color, colors.navSelectedIconLight);
    expect(iconOf('purchases').light!.color, colors.navIconLight);
  });
}
