// The shell at the four window sizes of the check. Phone: «☰» opens its own
// drawer with the sections, and no keys are shown under a finger. Tablet: the
// icon strip, with keys in the tooltips. Laptop and wide screen: the menu with
// labels, no keys until Alt alone is held, then the digits 1…9. Nothing
// overflows at any of them (a RenderFlex overflow fails the test by itself).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('390×844: «☰» opens the drawer; a finger sees no keys', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.phone);
    final shell = app.shell;
    final ShellDrawerHarness drawer = shell.drawer;
    expect(drawer.isOpen, isFalse);
    await shell.navMenuButton.touch();
    expect(drawer.isOpen, isTrue);
    final first = shell.sections.first;
    expect(shell.sideNavigation.keyTipOf(first), isNull);
    await drawer.tapScrim();
    expect(drawer.isOpen, isFalse);
  });

  testWidgets('820×1180: the strip of icons, the key in the tooltip', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: WindowSize.tablet,
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    final first = app.shell.sections.first;
    expect(nav.width, SideNavigation.railWidth);
    expect(nav.keyTipOf(first), isNull);
    expect(nav.tooltipOf(first), endsWith(' · Alt+1'));
    expect(app.shell.navMenuButton.exists, isFalse);
  });

  for (final size in const [Size(1280, 700), Size(1920, 1080)]) {
    testWidgets('${size.width.toInt()}×${size.height.toInt()}: the menu '
        'with labels, the digits while Alt is held', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: size,
        pinnedMenu: true,
      );
      final nav = app.shell.sideNavigation;
      final sections = app.shell.sections;
      expect(nav.width, SideNavigation.wideWidth);
      expect(nav.keyTipOf(sections[0]), isNull);
      await app.shell.holdAlt(const Duration(milliseconds: 300));
      expect(nav.keyTipOf(sections[0]), '1');
      expect(nav.keyTipOf(sections[8]), '9');
      await app.shell.releaseAlt();
      expect(app.shell.navMenuButton.exists, isFalse);
    });
  }
}
