// The side menu starts as the strip of icons. «☰» of the bar slides the whole
// menu out over the page, and in a wide window the pin there puts it beside the
// page; the pin of the panel shrinks it back. The choice is kept in the
// preferences of the database (`navCollapsed`).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui_prefs.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

const _wide = Size(1440, 900);

List<Object?> _saved(FakeRpc rpc) => [
  for (final p in rpc.paramsOf('ui.prefs.set'))
    if ((p['values'] as JsonMap?)?.containsKey(UiPrefKeys.navCollapsed) ??
        false)
      (p['values'] as JsonMap)[UiPrefKeys.navCollapsed],
];

void main() {
  testWidgets('nothing chosen: the strip of icons; «☰» opens the menu, the pin '
      'puts it beside the page and shrinks it back', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, window: _wide);
    final shell = app.shell;
    expect(shell.sideNavigation.width, SideNavigation.railWidth);
    expect(shell.topBar, isShown);
    expect(_saved(rpc), isEmpty);

    // «☰» stands at the start of the bar, beside the logo.
    expect(
      app.shell.expandMenuButton.rect.left - shell.sideNavigation.rect.right,
      lessThan(16),
    );
    await app.shell.expandMenuButton.tap();
    expect(app.shell.drawer.isOpen, isTrue);
    expect(app.shell.drawer.panel.rect.width, SideNavigation.wideWidth);

    await app.shell.pinMenuButton.tap();
    expect(app.shell.drawer.panel.exists, isFalse);
    expect(shell.sideNavigation.width, SideNavigation.wideWidth);
    expect(app.shell.expandMenuButton.exists, isFalse);
    expect(_saved(rpc), [false]);

    await app.shell.pinMenuButton.tap();
    expect(shell.sideNavigation.width, SideNavigation.railWidth);
    expect(_saved(rpc), [false, true]);
  });

  testWidgets('the slid-out menu closes on a section, on the page and on Esc', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: _wide);

    await app.shell.expandMenuButton.tap();
    await app.shell.drawer.tapScrim();
    expect(app.shell.drawer.isOpen, isFalse);

    await app.shell.expandMenuButton.tap();
    await app.shell.press(LogicalKeyboardKey.escape);
    expect(app.shell.drawer.isOpen, isFalse);

    await app.shell.expandMenuButton.tap();
    final code = app.shell.sections[1];
    await app.shell.navDrawer.byKey(WidgetHarness.kind, Key('nav-$code')).tap();
    expect(app.shell.drawer.isOpen, isFalse);
    expect(app.location, '/section/$code');
    expect(app.shell.sideNavigation.width, SideNavigation.railWidth);
  });

  testWidgets('leaving from the head of the slid-out menu closes it', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: _wide);
    await app.shell.expandMenuButton.tap();
    await app.shell.navDrawer
        .byKey(ButtonHarness.kind, const Key('base-button'))
        .tap();
    final menu = app.screen.first(ActionMenuHarness.kind);
    await menu.chooseExtra('base-menu-admin');
    expect(app.location, '/admin/base');
    expect(app.shell.drawer.isOpen, isFalse);
  });

  testWidgets('a narrow window opens the menu with «☰» and offers no pin', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1000, 700),
    );
    await app.shell.expandMenuButton.tap();
    expect(app.shell.drawer.isOpen, isTrue);
    expect(app.shell.pinMenuButton.exists, isFalse);
  });

  testWidgets('a phone has its «☰» only', (tester) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.phone);
    await app.shell.navMenuButton.touch();
    expect(app.shell.pinMenuButton.exists, isFalse);
    expect(app.shell.expandMenuButton.exists, isFalse);
  });

  for (final (collapsed, width) in [
    (false, SideNavigation.wideWidth),
    (true, SideNavigation.railWidth),
  ]) {
    testWidgets('the database keeps the choice: '
        '${collapsed ? 'the strip' : 'the whole panel'}', (tester) async {
      final rpc = standardRpc()
        ..on(
          'ui.prefs.get',
          (_) => {
            'values': {UiPrefKeys.navCollapsed: collapsed},
          },
        );
      final app = await pumpApp(
        tester,
        rpc,
        window: _wide,
        // The browser remembers the other choice, of another database.
        pinnedMenu: collapsed,
      );
      expect(app.shell.sideNavigation.width, width);
      expect(app.shell.expandMenuButton.exists, collapsed);
    });
  }
}
