// The side menu switches smoothly between the icon panel and the panel with
// labels (`DsDuration.navResize`): when the window crosses 1100 px, the width
// animates over frames and nothing overflows meanwhile. On the first build, and
// when system animations are off, the width is set immediately.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('narrowed and widened: the width moves through the frames', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1280, 700),
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    expect(nav.width, SideNavigation.wideWidth, reason: 'no motion at start');

    tester.view.physicalSize = const Size(1000, 700);
    await tester.pump();
    await tester.pump(DsDuration.navResize ~/ 2);
    expect(
      nav.width,
      inExclusiveRange(SideNavigation.railWidth, SideNavigation.wideWidth),
    );
    await tester.pumpAndSettle();
    expect(nav.width, SideNavigation.railWidth);

    tester.view.physicalSize = const Size(1440, 900);
    await tester.pump();
    await tester.pump(DsDuration.navResize ~/ 2);
    expect(
      nav.width,
      inExclusiveRange(SideNavigation.railWidth, SideNavigation.wideWidth),
    );
    await tester.pumpAndSettle();
    expect(nav.width, SideNavigation.wideWidth);
  });

  testWidgets('without the animations of the system: at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1280, 700),
      pinnedMenu: true,
    );
    tester.view.physicalSize = const Size(1000, 700);
    await tester.pump();
    await tester.pump();
    expect(app.shell.sideNavigation.width, SideNavigation.railWidth);
  });
}
