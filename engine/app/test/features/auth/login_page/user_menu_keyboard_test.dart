// A user menu opened with a click must answer ↓ / Enter rather than leave the
// keyboard where it was: it works from the keyboard like one opened by Enter. ↓
// / ↑ go through the items, Enter runs one, Esc closes the menu. Both places of
// the user items are covered: the chip of a wide window and the «⋮» menu of a
// narrow one (1280 px).
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/auth/auth_controller.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

Future<(TestApp, FakeRpc)> _signedIn(WidgetTester tester) async {
  final rpc = withAuth(standardRpc(), signedIn: annaId);
  final app = await pumpApp(
    tester,
    rpc,
    location: '/catalogs',
    store: {
      'session.period': '2026-03',
      AuthStoreKeys.lastBase(testServer): baseId,
      AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
    },
    pinnedMenu: true,
  );
  return (app, rpc);
}

void main() {
  testWidgets('the user menu opened by a click: ↓ to «Вийти», Enter', (
    tester,
  ) async {
    final (app, rpc) = await _signedIn(tester);
    final menu = await app.screen.userChip.openMenu();
    expect(menu.isOpen, isTrue);
    // On the web the arrows of the app scroll, so the menu takes them itself.
    expect(app.screen.arrowMenu.hasFocusInside, isTrue);

    for (var i = 0; i < 4; i++) {
      await menu.keys.arrowDown();
    }
    await menu.keys.enter();
    expect(rpc.count('auth.logout'), 1, reason: 'Enter ran «Вийти»');
    expect(app.location, startsWith('/login'));
  });

  testWidgets('the user menu opened by a click: ↓ ↑ Enter, Esc closes it', (
    tester,
  ) async {
    final (app, _) = await _signedIn(tester);
    var menu = await app.screen.userChip.openMenu();
    await menu.keys.escape();
    expect(menu.isOpen, isFalse, reason: 'Esc closes the menu');

    menu = await app.screen.userChip.openMenu();
    await menu.keys.arrowDown();
    await menu.keys.arrowDown();
    await menu.keys.arrowDown();
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(menu.isOpen, isFalse);
    expect(app.location, contains('tab=sessions'), reason: '«Хто працює»');
  });

  testWidgets('the menu «⋮» of a narrow window: ↓ to «Вийти», Enter', (
    tester,
  ) async {
    final (app, rpc) = await _signedIn(tester);
    tester.view.physicalSize = const Size(1000, 700);
    await tester.pumpAndSettle();
    expect(app.screen.userChip.chip.exists, isFalse);
    final menu = await app.shell.openAppMenu();
    expect(app.screen.arrowMenu.hasFocusInside, isTrue);
    // The version and the name on top are disabled: ↓ skips them.
    final enabled = [
      for (final e in menu.entries)
        if (e.isEnabled) e.label,
    ];
    final logout = enabled.indexOf('Вийти');
    expect(logout, greaterThan(0));
    for (var i = 0; i <= logout; i++) {
      await menu.keys.arrowDown();
    }
    await menu.keys.enter();
    expect(rpc.count('auth.logout'), 1, reason: 'Enter ran «Вийти»');
  });
}
