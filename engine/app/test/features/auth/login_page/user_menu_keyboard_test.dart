// A user menu opened with a click must answer ↓ / Enter rather than leave the
// keyboard where it was: it works from the keyboard like one opened by Enter. ↓
// / ↑ go through the items, Enter runs one, Esc closes the menu. The items of the
// user stand at the top of the «⋮» menu of the bar.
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
  );
  return (app, rpc);
}

void main() {
  testWidgets('the menu opened by a click: ↓ ↑ Enter, Esc closes it', (
    tester,
  ) async {
    final (app, _) = await _signedIn(tester);
    var menu = await app.shell.openAppMenu();
    expect(menu.isOpen, isTrue);
    // On the web the arrows of the app scroll, so the menu takes them itself.
    expect(app.screen.arrowMenu.hasFocusInside, isTrue);
    await menu.keys.escape();
    expect(menu.isOpen, isFalse, reason: 'Esc closes the menu');

    menu = await app.shell.openAppMenu();
    final enabled = [
      for (final e in menu.entries)
        if (e.isEnabled) e.label,
    ];
    final sessions = enabled.indexOf('Хто працює');
    expect(sessions, greaterThanOrEqualTo(0));
    for (var i = 0; i <= sessions + 1; i++) {
      await menu.keys.arrowDown();
    }
    await menu.keys.arrowUp();
    await menu.keys.enter();
    expect(menu.isOpen, isFalse);
    expect(app.location, contains('tab=sessions'), reason: '«Хто працює»');
  });

  for (final window in const [Size(1440, 900), Size(1000, 700)]) {
    testWidgets('${window.width.toInt()} px: ↓ to «Вийти», Enter', (
      tester,
    ) async {
      final (app, rpc) = await _signedIn(tester);
      tester.view.physicalSize = window;
      await tester.pumpAndSettle();
      final menu = await app.shell.openAppMenu();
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
      expect(app.location, startsWith('/login'));
    });
  }
}
