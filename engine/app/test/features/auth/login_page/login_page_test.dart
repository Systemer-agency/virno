// Login, the silent login, «Перший користувач», the loss of the session.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/auth/login_fields.dart';
import 'package:oblik/features/auth/login_page/login_page.dart';
import 'package:oblik/features/bases/bases_api.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../bases/first_run_wizard/first_run_wizard_harness.dart';
import '../server_password_dialog/server_password_dialog_harness.dart';

void main() {
  testWidgets('a server without users opens the app as before', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, location: '/catalogs');
    expect(app.location, '/catalogs');
    expect(rpc.count('auth.status.get'), 1);
    expect(app.screen.userChip.chip, isNotShown);
  });

  testWidgets('without a session the shell goes to the login screen and '
      'returns to the asked page after the login', (tester) async {
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      pinnedMenu: true,
    );
    expect(app.location, startsWith('/login'));
    expect(Uri.parse(app.location).queryParameters['from'], '/catalogs');
    // The shell asked the server nothing before the login.
    expect(rpc.count('meta.model'), 0);
    expect(app.screen.first(LoginHarness.kind), isShown);
    final login = app.login;
    expect(login.user(annaId), showsText('Анна Коваль — головний бухгалтер'));
    expect(login.user(olegId), showsText('Олег Петренко'));
    expect(app.screen, showsText('Анна Коваль — головний бухгалтер'));
    expect(app.screen, showsText('Олег Петренко'));
    // The first user has no password: she sets one to sign in (a login is
    // always with a password).
    expect(login.setPasswordNotice, showsTextContaining('Задайте пароль'));
    expect(login.submitButton, showsText('Задати пароль і увійти'));
    expect(login.submitButton.tooltip, contains('(Enter)'));
    expect(login.password.hasFocus, isTrue);

    await login.keys.enter();
    expect(login.password.errorText, 'Введіть пароль');
    await login.password.enterText('secret9');
    await login.repeat.enterText('secret8');
    await login.keys.enter();
    expect(login.repeat.errorText, 'Паролі не збігаються');
    expect(rpc.count('auth.password.set'), 0);

    await login.repeat.enterText('secret9');
    await login.keys.enter();
    expect(rpc.lastParams('auth.password.set'), {
      'baseId': baseId,
      'userId': annaId,
      'password': 'secret9',
    });
    expect(rpc.count('auth.login'), 0);
    expect(app.location, '/catalogs');
    expect(app.screen.userChip.chip, isShown);
    expect(app.screen, showsText('Анна Коваль'));
    // The token and the last user are kept for the next start.
    expect(
      app.store.getString(AuthStoreKeys.lastUser(testServer, baseId)),
      annaId,
    );
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, baseId)),
      '$baseId.secret-$annaId',
    );
  });

  testWidgets('↓ chooses a user with a password: the password field takes '
      'the focus, a wrong password shows under the field', (tester) async {
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(tester, rpc, pinnedMenu: true);
    expect(app.location, startsWith('/login'));

    final login = app.login;
    await login.keys.arrowDown();
    final password = login.password;
    expect(password, isShown);

    expect(login.passwordHint, isNotShown);
    await password.enterText('wrong');
    await login.keys.enter();
    expect(app.screen, showsText('Неправильний пароль'));
    // On one's own computer there is nobody to ask, so the screen says where to
    // find out how.
    expect(login.passwordHint, showsText(passwordForgottenHint));
    expect(app.location, startsWith('/login'));

    // The keyboard is in the field still: the next one replaces the refused.
    await login.keys.typeAtCaret('secret1');
    await login.keys.enter();
    expect(rpc.lastParams('auth.login'), {
      'baseId': baseId,
      'userId': olegId,
      'password': 'secret1',
    });
    expect(app.location, '/');
    expect(app.screen, showsText('Олег Петренко'));
  });

  // A user without a password is not signed in silently: she is preselected and
  // sets one.
  testWidgets('the last user without a password is not signed in '
      'silently: she is preselected and asked to set a password', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.lastUser(testServer, baseId): annaId,
      },
    );
    expect(app.location, startsWith('/login'));
    expect(rpc.count('auth.login'), 0);
    expect(rpc.count('auth.password.set'), 0);
    expect(app.login.setPasswordNotice, isShown);
  });

  testWidgets('a valid stored token needs no login at all', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
      pinnedMenu: true,
    );
    expect(app.location, '/catalogs');
    expect(rpc.count('auth.login'), 0);
    expect(app.screen, showsText('Олег Петренко'));
  });

  testWidgets('the keys of an older client without the server address are '
      'moved under it: the update logs nobody out', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.legacyLastBase: baseId,
        AuthStoreKeys.legacyToken(baseId): '$baseId.secret-$olegId',
        AuthStoreKeys.legacyLastUser(baseId): olegId,
      },
      pinnedMenu: true,
    );
    expect(app.location, '/catalogs');
    expect(rpc.count('auth.login'), 0);
    expect(app.screen, showsText('Олег Петренко'));
    expect(app.store.getString(AuthStoreKeys.lastBase(testServer)), baseId);
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, baseId)),
      '$baseId.secret-$olegId',
    );
    expect(
      app.store.getString(AuthStoreKeys.lastUser(testServer, baseId)),
      olegId,
    );
    expect(app.store.getString(AuthStoreKeys.legacyLastBase), isNull);
    expect(app.store.getString(AuthStoreKeys.legacyToken(baseId)), isNull);
    expect(app.store.getString(AuthStoreKeys.legacyLastUser(baseId)), isNull);
  });

  testWidgets('the keys of an older client are not moved to a server on '
      'another computer: they belong to the local server', (tester) async {
    const remote = 'http://192.168.1.10:17380';
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        StoreKeys.serverUrl: remote,
        AuthStoreKeys.legacyLastBase: baseId,
        AuthStoreKeys.legacyToken(baseId): '$baseId.secret-$olegId',
        AuthStoreKeys.legacyLastUser(baseId): olegId,
      },
    );
    // No token and no silent login with the local server's keys.
    expect(app.location, startsWith('/login'));
    expect(rpc.count('auth.login'), 0);
    expect(app.store.getString(AuthStoreKeys.token(remote, baseId)), isNull);
    expect(app.store.getString(AuthStoreKeys.lastBase(remote)), isNull);
    // The keys stay for the local server.
    expect(app.store.getString(AuthStoreKeys.legacyLastBase), baseId);
    expect(
      app.store.getString(AuthStoreKeys.legacyToken(baseId)),
      '$baseId.secret-$olegId',
    );
    expect(app.store.getString(AuthStoreKeys.legacyLastUser(baseId)), olegId);
  });

  testWidgets('an unkeyed last user is preselected on the login and moves '
      'under the server address', (tester) async {
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.legacyLastBase: baseId,
        AuthStoreKeys.legacyLastUser(baseId): olegId,
      },
    );
    expect(app.location, startsWith('/login'));
    expect(rpc.count('auth.login'), 0);
    // Олег (the last user) is chosen, and his password is asked for.
    await app.login.password.enterText('secret1');
    await app.login.keys.enter();
    expect(rpc.lastParams('auth.login'), {
      'baseId': baseId,
      'userId': olegId,
      'password': 'secret1',
    });
    expect(app.location, '/catalogs');
    expect(
      app.store.getString(AuthStoreKeys.lastUser(testServer, baseId)),
      olegId,
    );
    expect(app.store.getString(AuthStoreKeys.legacyLastUser(baseId)), isNull);
  });

  testWidgets('what the client remembers is keyed by the server address: '
      'the same base id of another server is not signed in with it', (
    tester,
  ) async {
    const other = 'http://192.168.1.10:17380';
    final rpc = withAuth(standardRpc());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        StoreKeys.serverUrl: other,
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.lastUser(testServer, baseId): annaId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-old',
      },
    );
    // Nothing is remembered for this server, so the login screen is shown, with
    // no silent login as the user of the other server.
    expect(app.location, startsWith('/login'));
    expect(rpc.count('auth.login'), 0);

    await app.login.keys.arrowDown();
    await app.login.password.enterText('secret1');
    await app.login.keys.enter();
    expect(rpc.lastParams('auth.login'), {
      'baseId': baseId,
      'userId': olegId,
      'password': 'secret1',
    });
    expect(app.store.getString(AuthStoreKeys.lastBase(other)), baseId);
    expect(app.store.getString(AuthStoreKeys.lastUser(other, baseId)), olegId);
    expect(
      app.store.getString(AuthStoreKeys.token(other, baseId)),
      '$baseId.secret-$olegId',
    );
    // The other server's base keeps its own token and user.
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, baseId)),
      '$baseId.secret-old',
    );
    expect(
      app.store.getString(AuthStoreKeys.lastUser(testServer, baseId)),
      annaId,
    );
  });

  testWidgets('a base without people asks for the first user', (tester) async {
    final rpc = withAuth(standardRpc(), needsFirstUser: true);
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(login.firstUser, isShown);
    expect(login.firstUser, showsTextContaining('позначено «Система»'));
    final form = login.firstUserFields;

    // The name is required; passwords must match.
    await form.submit();
    expect(form.name.errorText, 'Вкажіть ім\'я');
    expect(app.screen, showsText('Вкажіть ім\'я'));
    expect(rpc.count('auth.firstUser.create'), 0);

    await form.name.enterText('Анна Коваль');
    await form.password.enterText('secret1');
    await form.repeat.enterText('x');
    await form.submit();
    expect(app.screen, showsText('Паролі не збігаються'));

    await form.repeat.enterText('secret1');
    await form.submit();
    expect(rpc.lastParams('auth.firstUser.create'), {
      'baseId': baseId,
      'name': 'Анна Коваль',
      'password': 'secret1',
    });
    expect(app.location, '/');
  });

  // The first user of a database with no people becomes its «Адміністратор»: an
  // action of the server, with the password of its administrator; otherwise the
  // first one to reach the server would become it.
  testWidgets('the first user of a base without people asks for the '
      'password of the administrator of the server', (tester) async {
    final rpc = withServerAdmin(
      withAuth(
        standardRpc(),
        needsFirstUser: true,
        serverAdmin: serverAdminSet,
      ),
      also: {'auth.firstUser.create': null},
    );
    final app = await pumpApp(tester, rpc);
    final form = app.login.firstUserFields;
    await form.name.enterText('Анна Коваль');
    await form.password.enterText('secret1');
    await form.repeat.enterText('secret1');
    await form.submit();

    final password = ServerPasswordDialogHarness.on(app.screen);
    expect(password.title, 'Перший користувач бази');
    await password.enter('admin123');
    expect(rpc.lastParams('auth.firstUser.create'), {
      'baseId': baseId,
      'name': 'Анна Коваль',
      'password': 'secret1',
      'serverPassword': 'admin123',
    });
    expect(app.location, '/');
  });

  // The demo users of a demo database sign in with the password «demo», and the
  // login screen names it.
  testWidgets('a demo base names the password of its demo people; another '
      'base does not', (tester) async {
    final rpc = withAuth(standardRpc())
      ..onValue('infobase.list', {
        'bases': [
          {'id': baseId, 'name': 'Демо: Торгівля', 'template': 'demo_trade'},
          {'id': 'own', 'name': 'Моє підприємство', 'template': 'empty'},
        ],
      });
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(login.demoHint, showsText(demoPasswordHint));
    expect(demoPasswordHint, contains('пароль — demo'));
    await login.baseList.choose('Моє підприємство');
    expect(login.demoHint, isNotShown);
  });

  // A demo database made without its creator (a ready image,
  // `ledgerd seed-demo`) asks for the first user (the creator becomes its
  // «Адміністратор») and still lets a demo user in.
  testWidgets('a demo base before its creator: the first user or a demo '
      'person', (tester) async {
    const demoId = '0192f000-0000-7000-8000-0000000000d1';
    final rpc = withAuth(standardRpc())
      ..onValue('infobase.list', {
        'bases': [
          {'id': baseId, 'name': 'Демо: Торгівля', 'template': 'demo_trade'},
        ],
      })
      ..onValue('auth.user.list', {
        'base': {'id': baseId, 'name': 'Демо: Торгівля'},
        'needsFirstUser': true,
        'users': [
          userJson(
            demoId,
            'Оксана Демченко',
            position: 'Казначей',
            hasPassword: true,
          ),
        ],
      })
      ..on('auth.login', (p) => loginJson(demoId, 'Оксана Демченко'));
    final app = await pumpApp(tester, rpc);
    final login = app.login;
    expect(login.demoHint, isShown);
    expect(login.firstUser, showsTextContaining('ще немає адміністратора'));
    expect(login.firstUserFields.name.hasFocus, isTrue);
    expect(app.screen, showsText('Або увійдіть як демо-користувач'));
    expect(login.user(demoId), showsText('Оксана Демченко — Казначей'));

    await login.user(demoId).tap();
    expect(login.password.hasFocus, isTrue);
    await login.password.enterText('demo');
    await login.keys.enter();
    expect(rpc.lastParams('auth.login'), {
      'baseId': baseId,
      'userId': demoId,
      'password': 'demo',
    });
    expect(rpc.count('auth.firstUser.create'), 0);
    expect(app.location, '/');
  });

  testWidgets('1007 on any call returns to the login screen with the reason', (
    tester,
  ) async {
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
    expect(app.location, '/catalogs');

    // The session ended on the server: the next call answers 1007.
    rpc
      ..onError(
        'catalog.list',
        auth1007('SESSION_ENDED', 'ENDED_BY', 'Анна Коваль'),
      )
      ..on(
        'auth.status.get',
        (_) => {
          'mode': 'required',
          'authenticated': false,
          'network': {'local': true},
        },
      );
    await expectLater(
      rpc.call('catalog.list', {'type': 'counterparty'}),
      throwsA(anything),
    );
    await tester.pumpAndSettle();
    expect(app.location, startsWith('/login'));
    expect(Uri.parse(app.location).queryParameters['from'], '/catalogs');
    expect(app.login.message, isShown);
    expect(app.screen, showsText('Ваш сеанс завершив(-ла) Анна Коваль'));
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, baseId)),
      isNull,
    );
  });

  // 1007 FORBIDDEN rejects one call and the session stays, so the user is not
  // thrown out to the login at every rejection; a document opened by a direct
  // link shows «Немає доступу».
  testWidgets('1007 FORBIDDEN keeps the session; a document by a link shows '
      '«Немає доступу»', (tester) async {
    const refusal =
        'Немає права «Перегляд» для документів «Реалізація товарів і послуг». '
        'Зверніться до адміністратора бази.';
    const forbidden = RpcException(
      code: RpcErrorCode.auth,
      message: refusal,
      data: {'kind': 'FORBIDDEN', 'reason': 'NO_PERMISSION'},
    );
    final rpc = withAuth(standardRpc(), signedIn: annaId)
      ..onError('doc.get', forbidden);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
      },
      pinnedMenu: true,
    );
    expect(app.location, '/documents/$invoiceId');
    final error = app.documentForm.loadError;
    expect(error.isNoAccess, isTrue);
    expect(error, showsText('Немає доступу'));
    expect(error, showsText(refusal));
    expect(app.screen, hidesText('Документ не знайдено'));

    // The poll refused too: still signed in, the token is kept.
    app.feed
      ..failure = forbidden
      ..poll();
    await tester.pumpAndSettle();
    expect(app.location, '/documents/$invoiceId');
    expect(app.screen.userChip.chip, isShown);
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, baseId)),
      '$baseId.secret-$annaId',
    );

    // Once the right is granted, «Повторити» opens the document.
    app.feed.failure = null;
    rpc.onValue('doc.get', invoiceJson());
    await error.retry();
    expect(app.documentForm.subtitle, 'РН-000012 від 15.03.2026');
  });

  testWidgets('the poll answers 1007 «ended_by» — the login says who '
      'ended the session', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
    );
    expect(app.location, '/catalogs');
    // The client polls the database of its session.
    expect(rpc.count('changes.since'), greaterThan(0));

    // Анна ended the session: the next poll answers 1007 with the reason.
    app.feed
      ..failure = auth1007('SESSION_ENDED', 'ENDED_BY', 'Анна Коваль')
      ..poll();
    await tester.pumpAndSettle();
    expect(app.location, startsWith('/login'));
    expect(app.screen, showsText('Ваш сеанс завершив(-ла) Анна Коваль'));
  });

  testWidgets('the password changed in another tab: the poll answers 1007 '
      '«password_changed» — the login asks for the new password', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
    );
    expect(app.location, '/catalogs');

    app.feed
      ..failure = auth1007('SESSION_ENDED', 'PASSWORD_CHANGED', 'Олег Петренко')
      ..poll();
    await tester.pumpAndSettle();
    expect(app.location, startsWith('/login'));
    expect(app.screen, showsText('Пароль змінено. Увійдіть з новим паролем'));
  });

  testWidgets('«Вийти» ends the session and shows the login screen', (
    tester,
  ) async {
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
    await app.screen.userChip.logOut();
    expect(rpc.count('auth.logout'), 1);
    expect(app.location, startsWith('/login'));
    // Not signed in silently again: the token is gone.
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, baseId)),
      isNull,
    );
    expect(rpc.count('auth.login'), 0);
  });

  // After «Вийти» the login offers not the first user of the list but the one
  // who worked here last. The one who left is offered (and asked for his
  // password, never signed in silently), even after the window is reloaded.
  testWidgets('after «Вийти» the login offers the one who left, not the '
      'first of the list; after a reload too', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final store = <String, String>{
      'session.period': '2026-03',
      AuthStoreKeys.lastBase(testServer): baseId,
      AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
    };
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: store,
      pinnedMenu: true,
    );
    await app.screen.userChip.logOut();
    expect(app.location, startsWith('/login'));
    // Олег is the second of the list (Анна is the first)
    expect(app.login.offeredUser, olegId);
    expect(app.login.password.hasFocus, isTrue);
    expect(rpc.count('auth.login'), 0);

    // After a reload of the window the same user is offered and nobody is
    // signed in.
    final again = await pumpApp(
      tester,
      withAuth(standardRpc()),
      store: {
        AuthStoreKeys.lastBase(testServer): ?app.store.getString(
          AuthStoreKeys.lastBase(testServer),
        ),
        AuthStoreKeys.lastUser(testServer, baseId): ?app.store.getString(
          AuthStoreKeys.lastUser(testServer, baseId),
        ),
      },
      pinnedMenu: true,
    );
    expect(again.location, startsWith('/login'));
    expect(again.login.offeredUser, olegId);
  });

  // After «Вийти» the next user does not get the page of the previous one; the
  // same user still returns to where he was.
  testWidgets('after «Вийти» another person starts on his Головна; the same '
      'person goes back to his page', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
      pinnedMenu: true,
    );
    await app.screen.userChip.logOut();
    expect(Uri.parse(app.location).queryParameters['from'], '/catalogs');
    final login = app.login;
    await login.user(annaId).tap();
    await login.password.enterText('secret9');
    await login.repeat.enterText('secret9');
    await login.keys.enter();
    expect(rpc.count('auth.password.set'), 1);
    expect(app.location, '/');

    await app.typeAddress('/catalogs');
    await app.screen.userChip.logOut();
    await app.login.user(annaId).tap();
    await app.login.password.enterText('secret9');
    await app.login.keys.enter();
    expect(app.location, '/catalogs');
  });

  // Once another user has signed in, the one who pressed «Вийти» is no longer
  // the last one who worked here. When her session ends by itself, her page
  // stays hers: the one who left before does not get it.
  testWidgets('«Вийти», another person signs in and her session ends: the '
      'one who left before starts on his Головна, not on her page', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
      pinnedMenu: true,
    );
    await app.screen.userChip.logOut();
    await app.login.user(annaId).tap();
    await app.login.password.enterText('secret9');
    await app.login.repeat.enterText('secret9');
    await app.login.keys.enter();
    await app.typeAddress('/accounts');

    // Her session ends on the server (the administrator ended it).
    rpc.onError(
      'test.ended',
      auth1007('SESSION_ENDED', 'ENDED_BY', 'Адміністратор'),
    );
    await expectLater(rpc.call('test.ended'), throwsA(anything));
    await tester.pumpAndSettle();
    expect(Uri.parse(app.location).queryParameters['from'], '/accounts');
    await app.login.user(olegId).tap();
    await app.login.password.enterText('secret1');
    await app.login.keys.enter();
    expect(app.location, '/');
  });

  // The first user of a database with no people is a new user, so the page of
  // the one who left is not his (the same for «Перший користувач»).
  testWidgets('«Вийти», then the first user of a base without people: he '
      'starts on his Головна, not on the page of the one who left', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
      pinnedMenu: true,
    );
    rpc.onValue('auth.user.list', {
      'base': {'id': baseId, 'name': 'ТОВ «Приклад Трейд»'},
      'needsFirstUser': true,
      'users': <JsonMap>[],
    });
    await app.screen.userChip.logOut();
    expect(Uri.parse(app.location).queryParameters['from'], '/catalogs');
    final form = app.login.firstUserFields;
    await form.name.enterText('Анна Коваль');
    await form.password.enterText('secret1');
    await form.repeat.enterText('secret1');
    await form.submit();
    expect(rpc.count('auth.firstUser.create'), 1);
    expect(app.location, '/');
  });

  // A link to a screen (`/open?t=…`) is something the user has just followed,
  // not a page of the previous user, so it opens for whoever signs in (the link
  // page asks the server for that user).
  testWidgets('a link followed without a session opens its screen after the '
      'login of another person too', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
      pinnedMenu: true,
    );
    await app.screen.userChip.logOut();
    // {"kind":"CHART_OF_ACCOUNTS"}
    await app.typeAddress('/open?t=eyJraW5kIjoiQ0hBUlRfT0ZfQUNDT1VOVFMifQ');
    expect(
      Uri.parse(app.location).queryParameters['from'],
      '/open?t=eyJraW5kIjoiQ0hBUlRfT0ZfQUNDT1VOVFMifQ',
    );
    await app.login.user(annaId).tap();
    await app.login.password.enterText('secret9');
    await app.login.repeat.enterText('secret9');
    await app.login.keys.enter();
    expect(app.location, '/accounts');
  });

  testWidgets('a base that cannot be opened (an older data format) offers '
      '«Створити базу…»: the steps of the first start, no login needed', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc())
      ..onError(
        'auth.user.list',
        const RpcException(
          code: 1006,
          message:
              '«Демо»: Базу створено попередньою версією програми (формат даних '
              '0, ця версія працює з форматом 2). Створіть нову базу: екран '
              'входу → «Керування базами…» → «Створити базу…»',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/catalogs');
    expect(app.screen, showsTextContaining('Створіть нову базу'));
    await app.login.newBase();
    expect(app.screen.single(FirstRunWizardHarness.kind), isShown);
  });

  // The first start: no databases and nobody to sign in as. The new database
  // gets its first user from «Ваше ім'я» and «Пароль», and that user's session
  // is what fills a demo database with volume (`infobase.demo.extend` needs a
  // session in the database); its months are filled in the background once the
  // database is open.
  testWidgets('the first start without bases and users: a full demo base '
      'gets the first user, opens and is filled in the background', (
    tester,
  ) async {
    const id = 'nova-baza-5e6f';
    JsonMap seeding(String cursor, int done, {bool complete = false}) => {
      'volume': 'FULL',
      'from': '2025-01',
      'through': '2025-02',
      'cursor': cursor,
      'complete': complete,
      'months': 2,
      'monthsDone': done,
      'image': false,
    };
    final steps = [
      seeding('2025-01-31', 1),
      seeding('2025-02-28', 2, complete: true),
    ];
    JsonMap? made;
    final rpc =
        withServerAdmin(
            withAuth(standardRpc(), serverAdmin: serverAdminFirstStart),
          )
          ..on(
            'infobase.list',
            (_) => {
              'bases': [?made],
            },
          )
          ..onValue('infobase.template.list', [
            {
              'code': 'demo_trade',
              'label': 'ТОВ «Приклад Трейд» (торгівля)',
              'available': true,
              'years': [2025],
              'defaultYear': 2025,
              'volume': {
                'from': '2025-01',
                'through': '2025-02',
                'workingPeriodHint': '2025-02',
                'label': 'З січня 2025 року',
                'image': false,
              },
            },
          ])
          ..on('infobase.create', (p) {
            made = {
              'id': id,
              'name': p['name'],
              'template': 'demo_trade',
              'seeding': seeding('2024-12-31', 0),
            };
            return {
              'id': id,
              'token': '$id.secret-first',
              'session': {
                'id': 'sess-first',
                'base': {'id': id, 'name': p['name']},
                'user': {'id': 'u-first', 'name': 'Тестувальник'},
                'since': '2026-10-30T08:00:00.000Z',
              },
              'seeding': seeding('2024-12-31', 0),
            };
          })
          ..on('infobase.demo.extend', (_) => {'seeding': steps.removeAt(0)});
    final app = await pumpApp(tester, rpc, location: '/');
    // Nobody is signed in: the login screen is the first start.
    expect(app.location, startsWith('/login'));
    final firstRun = app.screen.single(FirstRunWizardHarness.kind);
    // Step 1 of 4: only the password of the program administrator, typed twice.
    expect(firstRun.step, 'admin');
    expect(firstRun.counter, showsText('Крок 1 з 4'));
    expect(firstRun.backButton, isNotShown);
    expect(firstRun.adminPassword.hasFocus, isTrue);
    expect(firstRun.adminNote, showsTextContaining('Запишіть цей пароль'));
    expect(firstRun.userName, isNotShown);

    await firstRun.next();
    expect(
      firstRun.adminPassword.errorText,
      'Придумайте пароль адміністратора програми',
    );
    expect(firstRun.adminPassword.hasFocus, isTrue);
    await firstRun.adminPassword.enterText('admin123');
    await firstRun.adminRepeat.enterText('admin124');
    await firstRun.next();
    expect(firstRun.adminRepeat.errorText, 'Паролі не збігаються');
    expect(firstRun.adminRepeat.hasFocus, isTrue);
    await firstRun.adminRepeat.enterText('admin123');
    await firstRun.next();

    // Step 2: a ready company; step 3: which one, in full by default.
    expect(firstRun.step, 'start');
    await firstRun.openDemoOptions();
    expect(firstRun.counter, showsText('Крок 3 з 4'));
    expect(firstRun.options.volume.value, DemoVolume.full);
    await firstRun.next();

    // Step 4: who works in it. Without a name nothing is created, and nothing
    // has been sent to the server before this.
    expect(firstRun.step, 'user');
    await firstRun.create();
    expect(firstRun.userName.errorText, 'Напишіть своє ім\'я');
    expect(firstRun.userPassword.errorText, isNotNull);
    expect(firstRun.userName.hasFocus, isTrue);
    expect(rpc.count('infobase.create'), 0);
    expect(rpc.count('server.adminPassword.set'), 0);

    await firstRun.fillUser('Тестувальник', 'секрет1');
    await firstRun.create();
    expect(rpc.lastParams('server.adminPassword.set'), {
      'password': 'admin123',
    });
    final params = rpc.lastParams('infobase.create');
    expect(params['volume'], 'FULL');
    expect(params.containsKey('year'), isFalse);
    expect(params['firstUser'], {
      'name': 'Тестувальник',
      'password': 'секрет1',
    });
    expect(params['serverPassword'], 'admin123');
    // The session of the first user is kept for the new database.
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, id)),
      '$id.secret-first',
    );
    expect(rpc.count('infobase.demo.extend'), 2);
    expect(rpc.lastParams('infobase.demo.extend'), {'id': id});
    expect(app.location, '/');
    expect(app.store.getString(StoreKeys.period), '2025-02');
  });

  testWidgets('«Створити базу…» of the login screen goes back to the login', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc())
      ..onError(
        'auth.user.list',
        const RpcException(code: 1006, message: 'Базу не вдалося відкрити'),
      );
    final app = await pumpApp(tester, rpc, location: '/catalogs');
    await app.login.newBase();
    final firstRun = app.screen.single(FirstRunWizardHarness.kind);
    await firstRun.back();
    expect(firstRun, isNotShown);
    expect(app.screen, showsText('Вхід у базу'));
  });

  // When a new release cannot open the database of the previous one, «Створити
  // базу…» shows its steps over a registry that still lists that database. The
  // demo database must be sent under the typed name: if it were always sent as
  // «Демо: <шаблон>», the name of the old database, it would be rejected
  // whatever name was typed.
  testWidgets('«Створити базу…» over a base that cannot be opened: the demo '
      'base gets the typed name; a free one is offered when the field is '
      'empty; a refused name is shown under «Назва бази»', (tester) async {
    const oldDemo = 'Демо: ТОВ «Приклад Трейд» (торгівля)';
    final rpc = withAuth(standardRpc())
      ..onValue('infobase.list', {
        'bases': [
          {'id': baseId, 'name': oldDemo, 'template': 'demo_trade'},
        ],
      })
      ..onError(
        'auth.user.list',
        const RpcException(
          code: 1006,
          message:
              '«$oldDemo»: Базу створено попередньою версією програми. '
              'Створіть нову базу: екран входу → «Керування базами…» → «Створити базу…»',
        ),
      )
      ..onValue('infobase.create', {'id': 'demo-2026-5e6f'});
    final app = await pumpApp(tester, rpc, location: '/catalogs');
    await app.login.newBase();
    final firstRun = app.screen.single(FirstRunWizardHarness.kind);
    await firstRun.openDemoOptions();
    // The old database has the template's name, so the offered name is
    // numbered.
    expect(firstRun.baseName.hintText, '$oldDemo (2)');
    // The old name typed again is rejected immediately, with the error under
    // the database name.
    await firstRun.baseName.enterText(oldDemo);
    await firstRun.next();
    expect(
      firstRun.baseName.errorText,
      'База з назвою «$oldDemo» уже є. Оберіть іншу назву',
    );
    expect(firstRun.step, 'demo');
    expect(rpc.count('infobase.create'), 0);

    await firstRun.baseName.enterText('Демо 2026');
    await firstRun.next();
    await firstRun.fillUser('Тестувальник', 'секрет1');
    await firstRun.create();
    final params = rpc.lastParams('infobase.create') as Map;
    expect(params['name'], 'Демо 2026');
    expect(params['template'], 'demo_trade');
    expect(params['firstUser'], {
      'name': 'Тестувальник',
      'password': 'секрет1',
    });
  });

  testWidgets('a name the server refuses (another client took it) is shown '
      'under «Назва бази» of its step', (tester) async {
    final rpc = withAuth(standardRpc())
      ..onError(
        'auth.user.list',
        const RpcException(code: 1006, message: 'Базу не вдалося відкрити'),
      )
      ..onError(
        'infobase.create',
        const RpcException(
          code: 1001,
          message: 'Помилка перевірки даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'name',
                'message':
                    'База з назвою «Демо 2026» уже є. Оберіть іншу назву',
              },
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/catalogs');
    await app.login.newBase();
    final firstRun = app.screen.single(FirstRunWizardHarness.kind);
    await firstRun.openDemoOptions();
    await firstRun.baseName.enterText('Демо 2026');
    await firstRun.next();
    await firstRun.fillUser('Тестувальник', 'секрет1');
    await firstRun.create();
    expect(firstRun.step, 'demo');
    expect(
      firstRun.baseName.errorText,
      'База з назвою «Демо 2026» уже є. Оберіть іншу назву',
    );
    expect(firstRun.baseName.hasFocus, isTrue);
    // What was typed on the other steps stays.
    await firstRun.baseName.enterText('Демо 2027');
    await firstRun.next();
    expect(firstRun.userName.text, 'Тестувальник');
  });
}
