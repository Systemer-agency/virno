// Tests «Змінити пароль» / «Задати пароль» (`PasswordDialog`): changing your
// own password needs the current one, the client checks the length and the
// repeat before `user.setPassword`, and a password is never removed.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/auth/password_dialog/password_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';

const _userId = '0192f000-0000-7000-8000-0000000000c1';

Future<DialogAnswer<PasswordOutcome>> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  bool self = false,
  bool hasPassword = false,
}) => openDialog<PasswordOutcome>(
  tester,
  (c) => showAppDialog<PasswordOutcome>(
    c,
    builder: (_) => PasswordDialog(
      userId: _userId,
      userName: 'Марія Коваль',
      hasPassword: hasPassword,
      self: self,
    ),
  ),
  rpc: rpc,
);

PasswordDialogHarness _dialog(WidgetTester tester) =>
    ScreenHarness(tester)
        .byKey(PasswordDialogHarness.kind, const Key('password-dialog'));

void main() {
  testWidgets('another user: the password is set without the current one', (
    tester,
  ) async {
    final rpc = FakeRpc()..on('user.setPassword', (_) => null);
    final answer = await _open(tester, rpc);
    final dialog = _dialog(tester);
    expect(dialog.title, 'Пароль користувача «Марія Коваль»');
    expect(dialog, showsTextContaining('буде записано в журнал змін'));
    expect(dialog.currentField, isNotShown);
    expect(dialog.clearButton, isNotShown);
    // The user replaces the given password with his own at the first login.
    expect(dialog.mustChangeField.isChecked, isTrue);

    await dialog.setPassword('секрет123');
    expect(rpc.lastParams('user.setPassword'), {
      'id': _userId,
      'password': 'секрет123',
      'mustChangePassword': true,
    });
    expect(answer.value, PasswordOutcome.changed);
  });

  testWidgets('another user: «Попросити змінити пароль…» switched off is '
      'sent as false', (tester) async {
    final rpc = FakeRpc()..on('user.setPassword', (_) => null);
    await _open(tester, rpc, hasPassword: true);
    final dialog = _dialog(tester);
    await dialog.mustChangeField.toggle();
    await dialog.setPassword('секрет123');
    expect(rpc.lastParams('user.setPassword'), {
      'id': _userId,
      'password': 'секрет123',
      'mustChangePassword': false,
    });
  });

  testWidgets('a short or unrepeated password is refused before the call', (
    tester,
  ) async {
    final rpc = FakeRpc()..on('user.setPassword', (_) => null);
    final answer = await _open(tester, rpc);
    final dialog = _dialog(tester);

    await dialog.newField.enterText('12345');
    await dialog.repeatField.enterText('54321');
    await dialog.saveButton.tap();
    expect(dialog.newField.errorText, 'Пароль має бути щонайменше 6 символів');
    expect(dialog.repeatField.errorText, 'Паролі не збігаються');
    expect(rpc.count('user.setPassword'), 0);
    expect(answer.closed, isFalse);
  });

  // A login always uses a password, so a password is never removed and there is
  // no «Прибрати пароль».
  testWidgets('the own password asks for the current one; it cannot be '
      'removed', (tester) async {
    final rpc = FakeRpc()..on('user.setPassword', (_) => null);
    final answer = await _open(tester, rpc, self: true, hasPassword: true);
    final dialog = _dialog(tester);
    expect(dialog.title, 'Змінити пароль');
    expect(dialog.currentField, isShown);
    expect(dialog.clearButton, isNotShown);

    await dialog.setPassword('новий123');
    expect(dialog.currentField.errorText, 'Введіть поточний пароль');
    expect(rpc.count('user.setPassword'), 0);

    await dialog.currentField.enterText('старий1');
    await dialog.saveButton.tap();
    expect(rpc.lastParams('user.setPassword'), {
      'id': _userId,
      'password': 'новий123',
      'currentPassword': 'старий1',
    });
    expect(answer.value, PasswordOutcome.changed);
  });
}
