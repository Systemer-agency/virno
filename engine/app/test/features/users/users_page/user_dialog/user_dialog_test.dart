// Checks the user dialog in isolation: a new user goes to `user.create` with
// the chosen roles; if none is chosen, it is rejected before reaching the
// server; nothing is preselected, even when the database has a single role or
// the list could not be read. A changed user goes to `user.update` with its
// version and, if the roles changed, to `access.userRoles.set`. Server errors
// stay under their fields or above the roles; Esc with changes asks.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/auth/auth_models.dart';
import 'package:oblik/features/users/users_page/user_dialog/user_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures_auth.dart';
import '../../access_fixtures.dart';
import 'user_dialog_harness.dart';

Future<(DialogAnswer<UserInfo>, UserDialogHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  UserInfo? user,
}) async {
  final answer = await openDialog<UserInfo>(
    tester,
    (c) => showAppDialog<UserInfo>(c, builder: (_) => UserDialog(user: user)),
    rpc: rpc,
  );
  return (answer, ScreenHarness(tester).first(UserDialogHarness.kind));
}

void main() {
  testWidgets('a new user: Enter goes to «Посада»; without a role Ctrl+Enter '
      'asks for one; with «Касир» — user.create with the roles', (
    tester,
  ) async {
    final rpc = withAccess(FakeRpc())
      ..on('user.create', (p) => userJson('new-id', p['name'].toString()));
    final (answer, dialog) = await _open(tester, rpc);
    expect(dialog.title, 'Новий користувач');
    expect(dialog, showsTextContaining('Скажіть людині її пароль'));
    expect(dialog.roles.labels, ['Адміністратор', 'Касир', 'Казначей']);
    expect(dialog.roles.checked, isEmpty);

    await dialog.nameField.enterText(' Олег Петренко ');
    await dialog.nameField.commit();
    expect(dialog.positionField.hasFocus, isTrue);
    await dialog.positionField.enterText('касир');
    await dialog.enterPassword('Пароль-1');
    await dialog.keys.submit();
    expect(rpc.count('user.create'), 0);
    expect(
      dialog.roles.error,
      'Виберіть ролі: без ролі користувач нічого не зможе в цій базі',
    );

    // Enter from «Посада» goes on to the checkboxes; Space would take
    // «Адміністратор», so ↓ instead: the second box is «Касир».
    await dialog.roles.box('cashier').toggle();
    expect(dialog.roles.error, isNull);
    await dialog.keys.submit();
    expect(rpc.lastParams('user.create'), {
      'name': 'Олег Петренко',
      'position': 'касир',
      'password': 'Пароль-1',
      'mustChangePassword': true,
      'roles': ['cashier'],
    });
    expect(answer.value?.id, 'new-id');
  });

  testWidgets('a base with one role: «Адміністратор» is not chosen by itself', (
    tester,
  ) async {
    final rpc = withAccess(FakeRpc())
      ..on('access.role.list', (_) => [adminRole])
      ..on('user.create', (p) => userJson('new-id', p['name'].toString()));
    final (answer, dialog) = await _open(tester, rpc);
    expect(dialog.roles.labels, ['Адміністратор']);
    expect(dialog.roles.checked, isEmpty);
    await dialog.nameField.enterText('Ірина');
    await dialog.enterPassword('Пароль-1');
    await dialog.keys.submit();
    expect(rpc.count('user.create'), 0);
    expect(
      dialog.roles.error,
      'Виберіть ролі: без ролі користувач нічого не зможе в цій базі',
    );
    await dialog.roles.box('administrator').toggle();
    await dialog.keys.submit();
    expect(rpc.lastParams('user.create'), {
      'name': 'Ірина',
      'password': 'Пароль-1',
      'mustChangePassword': true,
      'roles': ['administrator'],
    });
    expect(answer.closed, isTrue);
  });

  testWidgets('the roles cannot be read: the field says why, nobody is '
      'created', (tester) async {
    final rpc = withAccess(FakeRpc())
      ..onError(
        'access.role.list',
        const RpcException(
          code: RpcErrorCode.auth,
          data: {'kind': 'FORBIDDEN'},
          message: 'Немає права «Користувачі й ролі»',
        ),
      )
      ..on('user.create', (p) => userJson('new-id', p['name'].toString()));
    final (_, dialog) = await _open(tester, rpc);
    expect(dialog.rolesError.exists, isTrue);
    expect(dialog, showsTextContaining('Немає права «Користувачі й ролі»'));
    await dialog.nameField.enterText('Ірина');
    await dialog.enterPassword('Пароль-1');
    await dialog.keys.submit();
    expect(rpc.count('user.create'), 0);
    expect(
      dialog.roles.error,
      'Користувача не створено: переліку ролей бази немає, тож вибрати роль '
      'не можна',
    );
  });

  testWidgets('a user changed: user.update with its version; his roles from '
      'the server, a new set by access.userRoles.set', (tester) async {
    final rpc = withAccess(FakeRpc())
      ..on(
        'user.update',
        (p) => userJson(p['id'].toString(), p['name'].toString(), version: 4),
      )
      ..on('access.userRoles.set', (p) => effectiveJson(olegId, 'Олег'));
    final (answer, dialog) = await _open(
      tester,
      rpc,
      user: UserInfo.fromJson(
        userJson(olegId, 'Олег Петренко', position: 'касир', version: 3),
      ),
    );
    expect(dialog.title, 'Користувач «Олег Петренко»');
    expect(dialog.positionField.text, 'касир');
    expect(dialog, isNot(showsTextContaining('Скажіть людині її пароль')));
    expect(rpc.lastParams('access.effective.get'), {'user': olegId});
    expect(dialog.roles.checked, ['Касир']);

    await dialog.roles.box('treasurer').toggle();
    await dialog.positionField.enterText('старший касир');
    await dialog.keys.submit();
    expect(rpc.lastParams('user.update'), {
      'id': olegId,
      'version': 3,
      'name': 'Олег Петренко',
      'position': 'старший касир',
    });
    expect(rpc.lastParams('access.userRoles.set'), {
      'user': olegId,
      'roles': ['cashier', 'treasurer'],
    });
    expect(answer.value?.version, 4);
  });

  testWidgets('the roles unchanged — no access.userRoles.set; a refusal of '
      'the server keeps the dialog open with its text', (tester) async {
    final rpc = withAccess(FakeRpc())
      ..on(
        'user.update',
        (p) => userJson(p['id'].toString(), p['name'].toString(), version: 2),
      )
      ..onError(
        'access.userRoles.set',
        const RpcException(
          code: RpcErrorCode.businessRule,
          message:
              'Не можна залишити базу без користувача з правом «Користувачі '
              'й ролі»',
        ),
      );
    final (answer, dialog) = await _open(
      tester,
      rpc,
      user: UserInfo.fromJson(userJson(annaId, 'Анна Коваль', version: 1)),
    );
    expect(dialog.roles.checked, ['Адміністратор']);
    await dialog.positionField.enterText('бухгалтер');
    await dialog.keys.submit();
    expect(rpc.count('access.userRoles.set'), 0);
    expect(answer.closed, isTrue);

    final (again, second) = await _open(
      tester,
      rpc,
      user: UserInfo.fromJson(userJson(annaId, 'Анна Коваль', version: 1)),
    );
    await second.roles.box('administrator').toggle();
    await second.keys.submit();
    expect(rpc.count('access.userRoles.set'), 1);
    // Only the roles changed: no user.update.
    expect(rpc.count('user.update'), 1);
    expect(again.closed, isFalse);
    expect(second, showsTextContaining('Не можна залишити базу без'));
  });

  testWidgets('an empty name is refused; the server message stays under '
      '«Ім\'я»; Esc with changes asks', (tester) async {
    final rpc = withAccess(FakeRpc())
      ..onError(
        'user.create',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: {
            'messages': [
              {
                'field': 'name',
                'message': 'Користувач з іменем «Анна Коваль» уже є',
              },
            ],
          },
        ),
      );
    final (answer, dialog) = await _open(tester, rpc);
    await dialog.roles.box('cashier').toggle();
    await dialog.saveButton.tap();
    expect(dialog.nameField.errorText, 'Не заповнено поле «Ім\'я»');
    expect(rpc.count('user.create'), 0);

    await dialog.nameField.enterText('анна коваль');
    await dialog.enterPassword('Пароль-1');
    await dialog.saveButton.tap();
    expect(
      dialog.nameField.errorText,
      'Користувач з іменем «Анна Коваль» уже є',
    );
    expect(answer.closed, isFalse);

    await dialog.press(LogicalKeyboardKey.escape);
    final leave = dialog.screen.unsavedDialog(prefix: 'user-unsaved');
    expect(leave.exists, isTrue);
    await leave.discard();
    expect(answer.closed, isTrue);
  });

  testWidgets('a new user needs a password: none, short or another repeat is '
      'refused before the server; «Попросити змінити пароль…» is on and '
      'can be switched off', (tester) async {
    final rpc = withAccess(FakeRpc())
      ..on('user.create', (p) => userJson('new-id', p['name'].toString()));
    final (answer, dialog) = await _open(tester, rpc);
    expect(dialog.passwordField.isRequired, isTrue);
    expect(dialog.mustChangeField.isChecked, isTrue);
    await dialog.nameField.enterText('Марко Левченко');
    await dialog.roles.box('cashier').toggle();

    await dialog.keys.submit();
    expect(dialog.passwordField.errorText, 'Не заповнено поле «Пароль»');
    expect(dialog.screen.focusedFieldName, 'password');

    await dialog.passwordField.enterText('123');
    await dialog.keys.submit();
    expect(
      dialog.passwordField.errorText,
      'Пароль має бути щонайменше 6 символів',
    );

    await dialog.passwordField.enterText('Пароль-1');
    await dialog.repeatField.enterText('Пароль-2');
    await dialog.keys.submit();
    expect(dialog.repeatField.errorText, 'Паролі не збігаються');
    expect(rpc.count('user.create'), 0);

    await dialog.repeatField.enterText('Пароль-1');
    await dialog.mustChangeField.toggle();
    expect(dialog.mustChangeField.isChecked, isFalse);
    await dialog.keys.submit();
    expect(rpc.lastParams('user.create'), {
      'name': 'Марко Левченко',
      'password': 'Пароль-1',
      'mustChangePassword': false,
      'roles': ['cashier'],
    });
    expect(answer.closed, isTrue);
  });

  testWidgets('a user changed has no password fields', (tester) async {
    final (_, dialog) = await _open(
      tester,
      withAccess(FakeRpc()),
      user: UserInfo.fromJson(userJson(olegId, 'Олег Петренко')),
    );
    expect(dialog.passwordField.exists, isFalse);
    expect(dialog.mustChangeField.exists, isFalse);
  });
}
