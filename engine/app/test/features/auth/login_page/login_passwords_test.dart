// Tests the passwords of the login screen on a network server: a user without a
// password does not set it here, the database administrator does (otherwise
// whoever picked the name first would take the user over); a user whose
// password the administrator gave sets his own before the session
// (`PASSWORD_CHANGE_REQUIRED`).
import 'package:flutter_test/flutter_test.dart';

import '../../../support/fake_rpc.dart';

import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

/// `auth.user.list` of [withAuth] with Анна (no password) and Олег, and
/// [canSetFirstPassword].
void _users(FakeRpc rpc, {required bool canSetFirstPassword}) => rpc.on(
  'auth.user.list',
  (_) => <String, Object?>{
    'base': {'id': baseId, 'name': 'ТОВ «Приклад Трейд»'},
    'needsFirstUser': false,
    'canSetFirstPassword': canSetFirstPassword,
    'users': [
      userJson(annaId, 'Анна Коваль', position: 'головний бухгалтер'),
      userJson(olegId, 'Олег Петренко', hasPassword: true),
    ],
  },
);

const _adminSets = RpcException(
  code: RpcErrorCode.auth,
  message:
      'Пароль цій людині задає адміністратор бази: попросіть його задати '
      'вам пароль в «Адміністрування → Користувачі»',
  data: {'kind': 'FORBIDDEN', 'reason': 'ADMIN_SETS_PASSWORD'},
);

void main() {
  testWidgets('a network server: a person without a password sees who sets '
      'it instead of the fields, Enter sends nothing; a colleague with a '
      'password signs in as before', (tester) async {
    final rpc = withAuth(standardRpc());
    _users(rpc, canSetFirstPassword: false);
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(
      login.adminSetsPasswordNotice,
      showsTextContaining('Пароль цій людині задає адміністратор бази'),
    );
    expect(login.setPasswordNotice, isNotShown);
    expect(login.password, isNotShown);
    expect(login.repeat, isNotShown);
    expect(login.submitButton.isEnabled, isFalse);
    await login.keys.enter();
    expect(rpc.count('auth.password.set'), 0);
    expect(rpc.count('auth.login'), 0);

    await login.keys.arrowDown();
    expect(login.adminSetsPasswordNotice, isNotShown);
    expect(login.password.hasFocus, isTrue);
    await login.password.enterText('secret1');
    await login.keys.enter();
    expect(rpc.lastParams('auth.login'), {
      'baseId': baseId,
      'userId': olegId,
      'password': 'secret1',
    });
    expect(app.location, '/');
  });

  testWidgets('the server refuses the first password (1007 '
      'ADMIN_SETS_PASSWORD): the same explanation, the fields go', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc())
      ..onError('auth.password.set', _adminSets);
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(login.setPasswordNotice, isShown);
    await login.password.enterText('secret9');
    await login.repeat.enterText('secret9');
    await login.keys.enter();
    expect(rpc.count('auth.password.set'), 1);
    expect(login.adminSetsPasswordNotice, isShown);
    expect(login.password, isNotShown);
    expect(app.location, startsWith('/login'));
  });

  testWidgets('the password the administrator gave: PASSWORD_CHANGE_REQUIRED '
      'asks for one\'s own twice, the same one is refused, then '
      'auth.password.set with the given one signs in', (tester) async {
    final rpc = withAuth(standardRpc());
    final login0 = rpc.handlerOf('auth.login')!;
    var changed = false;
    rpc
      ..on('auth.login', (p) async {
        if (p['userId'] == olegId && p['password'] == 'secret1' && !changed) {
          throw const RpcException(
            code: RpcErrorCode.businessRule,
            message:
                'Адміністратор бази просить задати свій пароль: введіть новий '
                'пароль двічі',
            data: {'kind': 'PASSWORD_CHANGE_REQUIRED'},
          );
        }
        return login0(p);
      })
      ..on('auth.password.set', (p) {
        changed = true;
        return loginJson(olegId, 'Олег Петренко');
      });
    final app = await pumpApp(tester, rpc, pinnedMenu: true);
    final login = app.login;
    await login.keys.arrowDown();
    await login.password.enterText('secret1');
    await login.keys.enter();
    expect(rpc.count('auth.login'), 1);
    expect(app.location, startsWith('/login'));
    expect(
      login.changePasswordNotice,
      showsTextContaining('просить задати свій пароль'),
    );
    expect(login.submitButton, showsText('Задати пароль і увійти'));
    expect(login.submitButton.tooltip, contains('(Enter)'));
    expect(login.password.label, 'Новий пароль');
    expect(login.password.text, isEmpty);
    expect(login.password.hasFocus, isTrue);

    await login.password.enterText('secret1');
    await login.repeat.enterText('secret1');
    await login.keys.enter();
    expect(
      login.password.errorText,
      'Новий пароль має відрізнятися від пароля, який дав адміністратор',
    );
    expect(rpc.count('auth.password.set'), 0);

    await login.password.enterText('Мій-пароль-1');
    await login.repeat.enterText('Мій-пароль-2');
    await login.keys.enter();
    expect(login.repeat.errorText, 'Паролі не збігаються');
    expect(rpc.count('auth.password.set'), 0);

    await login.repeat.enterText('Мій-пароль-1');
    await login.keys.enter();
    expect(rpc.lastParams('auth.password.set'), {
      'baseId': baseId,
      'userId': olegId,
      'password': 'Мій-пароль-1',
      'currentPassword': 'secret1',
    });
    expect(app.location, '/');
    expect(app.screen, showsText('Олег Петренко'));
  });

  testWidgets('the given password changed meanwhile (currentPassword '
      'refused): back to «Пароль» with the message; ↑ to another person '
      'leaves the change', (tester) async {
    final rpc = withAuth(standardRpc())
      ..onError(
        'auth.login',
        const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'Адміністратор бази просить задати свій пароль',
          data: {'kind': 'PASSWORD_CHANGE_REQUIRED'},
        ),
      )
      ..onError(
        'auth.password.set',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: <String, Object?>{
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'currentPassword', 'message': 'Неправильний пароль'},
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    await login.keys.arrowDown();
    await login.password.enterText('secret1');
    await login.keys.enter();
    expect(login.changePasswordNotice, isShown);
    await login.password.enterText('Мій-пароль-1');
    await login.repeat.enterText('Мій-пароль-1');
    await login.keys.enter();
    expect(login.changePasswordNotice, isNotShown);
    expect(login.password.label, 'Пароль');
    expect(login.password.errorText, 'Неправильний пароль');
    expect(login.repeat, isNotShown);

    await login.password.enterText('secret1');
    await login.keys.enter();
    expect(login.changePasswordNotice, isShown);
    await login.keys.arrowUp();
    expect(login.changePasswordNotice, isNotShown);
    expect(login.setPasswordNotice, isShown);
  });
}
