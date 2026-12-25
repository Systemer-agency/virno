// The side panel of a wide window can be unpinned: the pin beside the logo
// shrinks it to the strip of icons, the logo of the strip slides the whole menu
// out over the page, and the pin there puts it back beside the page. The choice
// is kept in the preferences of the database (`navCollapsed`).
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

extension on TestApp {
  WidgetHarness id(Key key) => screen.byKey(WidgetHarness.kind, key);
  WidgetHarness get pinButton => id(const Key('nav-pin'));
  WidgetHarness get expandButton => id(const Key('nav-expand'));
}

List<Object?> _saved(FakeRpc rpc) => [
  for (final p in rpc.paramsOf('ui.prefs.set'))
    if ((p['values'] as JsonMap?)?.containsKey(UiPrefKeys.navCollapsed) ??
        false)
      (p['values'] as JsonMap)[UiPrefKeys.navCollapsed],
];

void main() {
  testWidgets('the pin shrinks the panel, the logo opens it, the pin puts it '
      'back', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, window: _wide);
    final shell = app.shell;
    expect(shell.sideNavigation.width, SideNavigation.wideWidth);
    expect(app.expandButton.exists, isFalse);

    await app.pinButton.tap();
    expect(shell.sideNavigation.width, SideNavigation.railWidth);
    expect(shell.topBar, isShown);
    expect(_saved(rpc), [true]);

    await app.expandButton.tap();
    expect(app.shell.drawer.isOpen, isTrue);
    expect(app.shell.drawer.panel.rect.width, SideNavigation.wideWidth);

    await app.pinButton.tap();
    expect(app.shell.drawer.panel.exists, isFalse);
    expect(shell.sideNavigation.width, SideNavigation.wideWidth);
    expect(_saved(rpc), [true, false]);
  });

  testWidgets('the slid-out menu closes on a section, on the page and on Esc', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: _wide);
    await app.pinButton.tap();

    await app.expandButton.tap();
    await app.shell.drawer.tapScrim();
    expect(app.shell.drawer.isOpen, isFalse);

    await app.expandButton.tap();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(app.shell.drawer.isOpen, isFalse);

    await app.expandButton.tap();
    final code = app.shell.sections[1];
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('nav-drawer')),
        matching: find.byKey(Key('nav-$code')),
      ),
    );
    await tester.pumpAndSettle();
    expect(app.shell.drawer.isOpen, isFalse);
    expect(app.location, '/section/$code');
    expect(app.shell.sideNavigation.width, SideNavigation.railWidth);
  });

  testWidgets('leaving from the head of the slid-out menu closes it', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: _wide);
    await app.pinButton.tap();
    await app.expandButton.tap();
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('nav-drawer')),
        matching: find.byKey(const Key('base-button')),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Ця база'));
    await tester.pumpAndSettle();
    expect(app.location, '/admin/base');
    expect(app.shell.drawer.isOpen, isFalse);
  });

  testWidgets(
    'a narrow window opens the menu from the logo and offers no pin',
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1000, 700),
      );
      await app.expandButton.tap();
      expect(app.shell.drawer.isOpen, isTrue);
      expect(app.pinButton.exists, isFalse);
    },
  );

  testWidgets('a phone has its «☰» only', (tester) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.phone);
    await app.shell.navMenuButton.touch();
    expect(app.pinButton.exists, isFalse);
    expect(app.expandButton.exists, isFalse);
  });

  testWidgets('the database keeps the choice', (tester) async {
    final rpc = standardRpc()
      ..on(
        'ui.prefs.get',
        (_) => {
          'values': {UiPrefKeys.navCollapsed: true},
        },
      );
    final app = await pumpApp(tester, rpc, window: _wide);
    expect(app.shell.sideNavigation.width, SideNavigation.railWidth);
    expect(app.expandButton.exists, isTrue);
  });
}
