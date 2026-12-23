// Tests «Змінити пароль адміністратора програми» (`ServerAdminPasswordDialog`):
// a change needs the current password, the first one (at the first start) does
// not; the error for a wrong current password stays under its field.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/auth/server_admin_password_dialog/server_admin_password_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import 'server_admin_password_dialog_harness.dart';

Future<DialogAnswer<ServerAdminPasswordOutcome>> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  required bool first,
}) => openDialog<ServerAdminPasswordOutcome>(
  tester,
  (c) => showAppDialog<ServerAdminPasswordOutcome>(
    c,
    builder: (_) => ServerAdminPasswordDialog(first: first),
  ),
  rpc: rpc,
);

FakeRpc _server() => FakeRpc()
  ..on('server.adminPassword.set', (p) {
    if (p.containsKey('serverPassword') && p['serverPassword'] != 'admin123') {
      throw const RpcException(
        code: RpcErrorCode.auth,
        message: 'Неправильний пароль адміністратора програми',
        data: {'kind': 'FORBIDDEN', 'reason': 'SERVER_PASSWORD'},
      );
    }
    return {'ok': true};
  })
  ..onValue('auth.status.get', {
    'mode': 'required',
    'authenticated': false,
    'serverAdmin': {'passwordSet': true, 'source': 'CATALOG'},
  });

void main() {
  testWidgets('a change asks for the current password; a wrong one stays '
      'under its field', (tester) async {
    final rpc = _server();
    final answer = await _open(tester, rpc, first: false);
    final dialog = ServerAdminPasswordDialogHarness.on(ScreenHarness(tester));
    expect(dialog.title, 'Змінити пароль адміністратора програми');
    expect(dialog.currentField, isShown);

    await dialog.setPassword('новий123');
    expect(
      dialog.currentField.errorText,
      'Введіть чинний пароль адміністратора програми',
    );
    expect(rpc.count('server.adminPassword.set'), 0);

    await dialog.currentField.enterText('wrong1');
    await dialog.saveButton.tap();
    expect(
      dialog.currentField.errorText,
      'Неправильний пароль адміністратора програми',
    );

    await dialog.currentField.enterText('admin123');
    await dialog.saveButton.tap();
    expect(rpc.lastParams('server.adminPassword.set'), {
      'password': 'новий123',
      'serverPassword': 'admin123',
    });
    expect(answer.value, ServerAdminPasswordOutcome.saved);
  });

  testWidgets('the first password: no current one; short or unrepeated is '
      'refused before the call', (tester) async {
    final rpc = _server();
    final answer = await _open(tester, rpc, first: true);
    final dialog = ServerAdminPasswordDialogHarness.on(ScreenHarness(tester));
    expect(dialog.title, 'Задати пароль адміністратора програми');
    expect(dialog.currentField, isNotShown);

    await dialog.newField.enterText('123');
    await dialog.repeatField.enterText('124');
    await dialog.saveButton.tap();
    expect(dialog.newField.errorText, 'Пароль має бути щонайменше 6 символів');
    expect(dialog.repeatField.errorText, 'Паролі не збігаються');
    expect(rpc.count('server.adminPassword.set'), 0);

    await dialog.setPassword('admin123');
    expect(rpc.lastParams('server.adminPassword.set'), {
      'password': 'admin123',
    });
    expect(answer.value, ServerAdminPasswordOutcome.saved);
  });
}
