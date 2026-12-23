// Tests «Пароль адміністратора програми» (`ServerPasswordDialog`): the password
// is asked at the moment of a server action and checked on the server before
// the dialog closes; the error for a wrong one stays under the field.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/auth/server_password_dialog/server_password_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import 'server_password_dialog_harness.dart';

RpcException _refused(String reason, String message) => RpcException(
  code: RpcErrorCode.auth,
  message: message,
  data: {'kind': 'FORBIDDEN', 'reason': reason},
);

/// A fake server whose administrator password is «admin123».
FakeRpc serverWithPassword() => FakeRpc()
  ..on('server.journal.list', (p) {
    if (p['serverPassword'] != 'admin123') {
      throw _refused(
        'SERVER_PASSWORD',
        'Неправильний пароль адміністратора програми',
      );
    }
    return {'items': <Object?>[], 'nextBefore': null};
  });

void main() {
  testWidgets('the password is checked by the server: a wrong one stays '
      'under the field, the right one closes the dialog with it', (
    tester,
  ) async {
    final rpc = serverWithPassword();
    final answer = await openDialog<String>(
      tester,
      (c) => showAppDialog<String>(
        c,
        builder: (_) => const ServerPasswordDialog(action: 'Створити базу'),
      ),
      rpc: rpc,
    );
    final dialog = ServerPasswordDialogHarness.on(ScreenHarness(tester));
    expect(dialog.title, 'Створити базу');
    expect(dialog, showsText('Пароль адміністратора програми'));
    expect(dialog, showsTextContaining('під час першого запуску'));
    expect(dialog.passwordField.hasFocus, isTrue);

    await dialog.continueButton.tap();
    expect(
      dialog.passwordField.errorText,
      'Введіть пароль адміністратора програми',
    );
    expect(rpc.count('server.journal.list'), 0);

    await dialog.enter('wrong1');
    expect(
      dialog.passwordField.errorText,
      'Неправильний пароль адміністратора програми',
    );
    expect(answer.closed, isFalse);

    // Typed anew without clearing: the wrong password is selected whole.
    expect(dialog.passwordField.hasFocus, isTrue);
    await dialog.keys.typeAtCaret('admin123');
    expect(dialog.passwordField.text, 'admin123');
    await dialog.keys.enterAsTheBrowser();
    expect(rpc.lastParams('server.journal.list'), {
      'serverPassword': 'admin123',
      'limit': 1,
    });
    expect(answer.value, 'admin123');
  });

  testWidgets('a server without the password set says why, in the dialog', (
    tester,
  ) async {
    final rpc = FakeRpc()
      ..on(
        'server.journal.list',
        (_) => throw _refused(
          'SERVER_PASSWORD_NOT_SET',
          'Пароль адміністратора програми ще не задано. Його задає оператор '
              'сервера',
        ),
      );
    final answer = await openDialog<String>(
      tester,
      (c) => showAppDialog<String>(
        c,
        builder: (_) => const ServerPasswordDialog(action: 'Створити базу'),
      ),
      rpc: rpc,
    );
    final dialog = ServerPasswordDialogHarness.on(ScreenHarness(tester));
    await dialog.enter('admin123');
    expect(dialog, showsTextContaining('ще не задано'));
    expect(answer.closed, isFalse);
  });
}
