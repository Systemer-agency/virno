// The side menu starts with the names of the sections. «Згорнути меню» under them
// leaves their pictures only, «Розгорнути меню» brings the names back; the choice is
// kept in the preferences of the database (`navCollapsed`). A window with no room
// for the names beside the page slides the whole menu out over it instead.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui_prefs.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';
import '../../support/test_app.dart';

const _wide = Size(1440, 900);
const _narrow = Size(1000, 700);

List<Object?> _saved(FakeRpc rpc) => [
  for (final p in rpc.paramsOf('ui.prefs.set'))
    if ((p['values'] as JsonMap?)?.containsKey(UiPrefKeys.navCollapsed) ??
        false)
      (p['values'] as JsonMap)[UiPrefKeys.navCollapsed],
];

final _signedIn = {
  'session.period': '2026-03',
  AuthStoreKeys.lastBase(testServer): baseId,
  AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
};

void main() {
  testWidgets('nothing chosen: the menu with the names; «Згорнути меню» leaves '
      'the pictures, «Розгорнути меню» brings the names back', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, window: _wide);
    final shell = app.shell;
    final nav = shell.sideNavigation;
    expect(nav.width, SideNavigation.wideWidth);
    expect(shell.foldMenuButton, showsText('Згорнути меню'));
    expect(nav.entryOf('sales'), showsText('Продаж'));
    expect(_saved(rpc), isEmpty);

    await shell.foldMenuButton.tap();
    expect(nav.width, SideNavigation.railWidth);
    expect(nav.entryOf('sales'), hidesText('Продаж'));
    expect(nav.tooltipOf('sales'), startsWith('Продаж'));
    expect(shell.tipOf(shell.foldMenuButton), 'Розгорнути меню');
    expect(shell.drawer.isOpen, isFalse);
    expect(_saved(rpc), [true]);

    await shell.foldMenuButton.tap();
    expect(nav.width, SideNavigation.wideWidth);
    expect(_saved(rpc), [true, false]);
  });

  testWidgets('with the keyboard too: Enter on «Згорнути меню»', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: _wide);
    await app.shell.foldMenuButton.focus();
    await app.shell.foldMenuButton.keys.enter();
    expect(app.shell.sideNavigation.width, SideNavigation.railWidth);
  });

  testWidgets(
    'a narrow window has the pictures; the whole menu slides out over '
    'the page and the choice of a wide window stays',
    (tester) async {
      final rpc = standardRpc();
      final app = await pumpApp(tester, rpc, window: _narrow);
      final shell = app.shell;
      expect(shell.sideNavigation.width, SideNavigation.railWidth);

      await shell.foldMenuButton.tap();
      expect(shell.drawer.isOpen, isTrue);
      expect(shell.drawer.panel.rect.width, SideNavigation.wideWidth);
      // «Згорнути меню» of the slid-out menu puts it away.
      await shell.navDrawer
          .byKey(WidgetHarness.kind, const Key('nav-fold'))
          .tap();
      expect(shell.drawer.isOpen, isFalse);
      expect(_saved(rpc), isEmpty);
    },
  );

  testWidgets('the slid-out menu closes on a section, on the page and on Esc', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: _narrow);
    final shell = app.shell;

    await shell.foldMenuButton.tap();
    await shell.drawer.tapScrim();
    expect(shell.drawer.isOpen, isFalse);

    await shell.foldMenuButton.tap();
    await shell.press(LogicalKeyboardKey.escape);
    expect(shell.drawer.isOpen, isFalse);

    await shell.foldMenuButton.tap();
    final code = shell.sections[1];
    await shell.navDrawer.byKey(WidgetHarness.kind, Key('nav-$code')).tap();
    expect(shell.drawer.isOpen, isFalse);
    expect(app.location, '/section/$code');
    expect(shell.sideNavigation.width, SideNavigation.railWidth);
  });

  for (final folded in [false, true]) {
    testWidgets('«Вийти» is under the sections of the '
        '${folded ? 'menu of pictures' : 'menu with names'} and ends the '
        'session', (tester) async {
      final rpc = withAuth(standardRpc(), signedIn: annaId);
      final app = await pumpApp(
        tester,
        rpc,
        window: _wide,
        store: _signedIn,
        foldedMenu: folded,
      );
      final shell = app.shell;
      final exit = shell.logoutButton;
      expect(shell.tipOf(exit), startsWith('Вийти: '));
      expect(exit.rect.top, greaterThan(shell.foldMenuButton.rect.top));
      expect(
        exit.rect.bottom,
        lessThanOrEqualTo(shell.sideNavigation.rect.bottom),
      );
      await exit.tap();
      expect(rpc.count('auth.logout'), 1);
      expect(app.location, startsWith('/login'));
    });
  }

  testWidgets('no session, no «Вийти»', (tester) async {
    final app = await pumpApp(tester, standardRpc(), window: _wide);
    expect(app.shell.foldMenuButton, isShown);
    expect(app.shell.logoutButton, isNotShown);
  });

  testWidgets('a phone has no «Згорнути меню»', (tester) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.phone);
    await app.shell.navMenuButton.touch();
    expect(app.shell.foldMenuButton.exists, isFalse);
  });

  for (final (collapsed, width) in [
    (false, SideNavigation.wideWidth),
    (true, SideNavigation.railWidth),
  ]) {
    testWidgets('the database keeps the choice: '
        '${collapsed ? 'the pictures' : 'the names'}', (tester) async {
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
        foldedMenu: !collapsed,
      );
      expect(app.shell.sideNavigation.width, width);
    });
  }
}
