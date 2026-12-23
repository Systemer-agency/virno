// The server address card in the settings: the state of the connection and a
// new address that is validated and stored (polling goes over the transport of
// that address).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/local_backend/local_backend.dart';
import 'package:oblik/core/storage/key_value_store.dart';

import '../../features/auth/server_admin_password_dialog/server_admin_password_dialog_harness.dart';
import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('the card shows the address the client talks to', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/settings');
    final ServerSettingsCardHarness card = app.screen.serverSettings;
    expect(card, isShown);
    expect(card.url, isShown);
    expect(card.applyButton, isShown);
  });

  testWidgets('settings change the server URL', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/settings');
    expect(app.screen, showsText('Сервер на зв\'язку'));
    expect(app.screen, showsTextContaining('Версія сервера: 0.1.0'));
    await app.screen.serverUrl.enterText('ftp://wrong');
    await app.screen.serverUrlApply.tap();
    expect(
      app.screen.serverUrl.errorText,
      'Підтримуються лише протоколи http і https',
    );
    expect(app.screen, showsText('Підтримуються лише протоколи http і https'));

    await app.screen.serverUrl.enterText('http://192.0.2.10:9000');
    await app.screen.serverUrlApply.tap();
    expect(app.store.getString(StoreKeys.serverUrl), 'http://192.0.2.10:9000');
  });

  testWidgets('the address is copied for agents and scripts', (tester) async {
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(tester, standardRpc(), location: '/settings');
    await app.screen.serverSettings.copyButton.tap();
    expect(clipboard.copied, [app.screen.serverUrl.text]);
    expect(app.screen, showsTextContaining('Адресу скопійовано'));
  });

  testWidgets(
    'the desktop build returns from a remote server to its local one',
    (tester) async {
      final local = LocalBackendController(
        starter: () async => LocalBackendRunning(
          Uri.parse('http://127.0.0.1:17380'),
          owned: true,
        ),
      );
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/settings',
        store: const {
          'session.period': '2026-03',
          StoreKeys.serverUrl: 'http://192.0.2.10:9000',
        },
        overrides: [localBackendProvider.overrideWithValue(local)],
      );
      expect(app.screen.serverUrl.text, 'http://192.0.2.10:9000');
      await app.screen.serverSettings.resetButton.tap();
      expect(app.store.getString(StoreKeys.serverUrl), isNull);
      expect(app.screen.serverUrl.text, 'http://127.0.0.1:17380');
    },
  );

  // The server administrator password: set, or changed with the current one;
  // when the server environment supplies it, it is read-only and shows its
  // variable.
  testWidgets('the password of the administrator of the server: changed with '
      'the current one', (tester) async {
    final rpc = withServerAdmin(
      withAuth(standardRpc(), signedIn: annaId, serverAdmin: serverAdminSet),
    );
    final app = await pumpApp(tester, rpc, location: '/settings');
    final card = app.screen.serverSettings;
    expect(card.adminPassword, showsTextContaining('Задано'));
    await card.adminPasswordButton.tap();
    final dialog = ServerAdminPasswordDialogHarness.on(app.screen);
    await dialog.currentField.enterText('admin123');
    await dialog.setPassword('новий123');
    expect(rpc.lastParams('server.adminPassword.set'), {
      'password': 'новий123',
      'serverPassword': 'admin123',
    });
    expect(app.screen, showsText('Пароль адміністратора програми збережено'));
  });

  testWidgets('a password of the environment of the server is read-only', (
    tester,
  ) async {
    final rpc = withAuth(
      standardRpc(),
      signedIn: annaId,
      serverAdmin: const {'passwordSet': true, 'source': 'ENVIRONMENT'},
    );
    final app = await pumpApp(tester, rpc, location: '/settings');
    final card = app.screen.serverSettings;
    expect(
      card.adminPassword,
      showsTextContaining('OBLIK_SERVER_ADMIN_PASSWORD'),
    );
    expect(card.adminPasswordButton, isNotShown);
  });
}
