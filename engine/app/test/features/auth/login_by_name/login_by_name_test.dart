// Tests the login on a server open to the internet
// (`auth.status.get {loginByName: true}`): the first page asks for the name of
// the database, the user's own name and the password, asks the server for no
// list, and remembers the names, so that later only the password is typed, and
// offers the databases it has signed in to before.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show SizedBox;
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../bases/bases_manager/bases_manager_harness.dart';
import '../server_password_dialog/server_password_dialog_harness.dart';

const _base = 'ТОВ «Приклад Трейд»';
const _oleg = 'Олег Петренко';
const _other = 'ФОП Приклад';
const _wrong = "Неправильна назва бази, ім'я або пароль";

/// What the client remembers after Олег worked here.
final _remembered = {
  'session.period': '2026-03',
  AuthStoreKeys.lastBase(testServer): baseId,
  AuthStoreKeys.lastUser(testServer, baseId): olegId,
  AuthStoreKeys.baseName(testServer, baseId): _base,
  AuthStoreKeys.userName(testServer, baseId): _oleg,
};

/// The database of [_remembered] and one more, the latest first.
final _two = jsonEncode([
  {'id': baseId, 'base': _base, 'user': _oleg},
  {'id': 'other', 'base': 'ФОП Приклад', 'user': 'Ірина'},
]);

/// The server listed nothing: the client did not even ask.
void _askedForNoList(FakeRpc rpc) {
  for (final method in [
    'infobase.list',
    'infobase.listAll',
    'auth.user.list',
  ]) {
    expect(rpc.count(method), 0, reason: method);
  }
}

void main() {
  testWidgets('a new browser: the first page asks for the database, the name '
      'and the password, Enter goes from field to field and signs in', (
    tester,
  ) async {
    final rpc = withLoginByName(standardRpc());
    final app = await pumpApp(tester, rpc);
    expect(app.location, startsWith('/login'));
    final login = app.loginByName;
    expect(login.base.text, isEmpty);
    expect(login.user.text, isEmpty);
    expect(login.base.hasFocus, isTrue);
    _askedForNoList(rpc);

    await login.base.enterText('тов приклад трейд');
    await login.keys.enter();
    expect(login.user.hasFocus, isTrue);
    await login.user.enterText(_oleg);
    await login.keys.enter();
    expect(login.password.hasFocus, isTrue);
    expect(rpc.count('auth.name.login'), 0);
    await login.password.enterText('secret1');
    await login.keys.enter();
    expect(rpc.lastParams('auth.name.login'), {
      'base': 'тов приклад трейд',
      'user': _oleg,
      'password': 'secret1',
    });
    expect(app.location, '/');
  });

  testWidgets('after the logout only the password is asked for', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      pinnedMenu: true,
    );
    await app.loginByName.logIn('приклад трейд', _oleg, 'secret1');
    expect(app.location, '/');
    await app.screen.userChip.logOut();
    final login = app.loginByName;
    // The names as the server knows them, not as they were typed.
    expect(login.base.text, _base);
    expect(login.user.text, _oleg);
    expect(login.password.text, isEmpty);
    expect(login.password.hasFocus, isTrue);
  });

  testWidgets('one database known: nothing to choose from', (tester) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      store: _remembered,
    );
    expect(app.loginByName.recentButton, isNotShown);
  });

  testWidgets('two databases signed in to before: «Нещодавні бази» fills the '
      'names of the chosen one, and only its password is left', (tester) async {
    final rpc = withLoginByName(standardRpc());
    final app = await pumpApp(
      tester,
      rpc,
      store: {..._remembered, AuthStoreKeys.recentBases(testServer): _two},
    );
    final login = app.loginByName;
    _askedForNoList(rpc);
    // Typed in the field that keeps the focus: the choice replaces it too.
    await login.base.enterText('щось своє');
    await login.password.enterText('чужий');
    await login.base.focus();
    await login.chooseRecent('other');
    expect(login.base.text, 'ФОП Приклад');
    expect(login.user.text, 'Ірина');
    expect(login.password.text, isEmpty);
    expect(login.password.hasFocus, isTrue);
    await login.password.enterText('secret1');
    await login.keys.enter();
    expect(rpc.lastParams('auth.name.login'), {
      'base': 'ФОП Приклад',
      'user': 'Ірина',
      'password': 'secret1',
    });
  });

  testWidgets('a database signed in to joins «Нещодавні бази», the latest '
      'first', (tester) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.recentBases(testServer): jsonEncode([
          {'id': 'other', 'base': 'ФОП Приклад', 'user': 'Ірина'},
        ]),
      },
      pinnedMenu: true,
    );
    await app.loginByName.logIn('приклад трейд', _oleg, 'secret1');
    await app.screen.userChip.logOut();
    await app.loginByName.recentButton.tap();
    expect(MenuHarness(tester).labels, [_base, 'ФОП Приклад']);
  });

  testWidgets('a returning person goes back to the page the link names', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      location: '/catalogs',
      store: _remembered,
    );
    final login = app.loginByName;
    expect(login.base.text, _base);
    expect(login.password.hasFocus, isTrue);
    await login.password.enterText('secret1');
    await login.keys.enter();
    expect(app.location, '/catalogs');
  });

  testWidgets(
    'the address of the login with a session still valid (a bookmark, '
    'the history of the browser) opens the program',
    (tester) async {
      final app = await pumpApp(
        tester,
        withLoginByName(standardRpc(), signedIn: true),
        location: '/login',
        store: {
          ..._remembered,
          AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
        },
        pinnedMenu: true,
      );
      expect(app.location, '/');
      expect(app.screen, showsText(_oleg));
    },
  );

  testWidgets('the page the address of the login names opens too', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc(), signedIn: true),
      location: '/login?from=%2Fcatalogs',
      store: {
        ..._remembered,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
    );
    expect(app.location, '/catalogs');
  });

  testWidgets('the login asks for the databases only when it knows whether '
      'there is a session', (tester) async {
    final rpc = withLoginByName(standardRpc(), signedIn: true);
    final status = rpc.handlerOf('auth.status.get')!;
    final list = rpc.handlerOf('infobase.list')!;
    // Before the answer the client does not send its session, and the server
    // refuses the list.
    var known = false;
    var early = false;
    rpc
      ..on('auth.status.get', (p) async {
        await Future<void>.delayed(const Duration(milliseconds: 20));
        known = true;
        return status(p);
      })
      ..on('infobase.list', (p) {
        early = early || !known;
        return list(p);
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/login',
      store: _remembered,
    );
    expect(app.location, '/');
    expect(early, isFalse);
  });

  testWidgets('empty fields are named, and a refusal does not say which of the '
      'three is wrong', (tester) async {
    final rpc = withLoginByName(standardRpc());
    final app = await pumpApp(tester, rpc);
    final login = app.loginByName;
    await login.submitButton.tap();
    expect(login.base, showsText('Введіть назву бази'));
    expect(login.user, showsText("Введіть своє ім'я"));
    expect(login.password, showsText('Введіть пароль'));
    expect(login.base.hasFocus, isTrue);
    expect(rpc.count('auth.name.login'), 0);

    await login.logIn('ТОВ Інше', _oleg, 'secret1');
    expect(login.password, showsText(_wrong));
    expect(login, isNot(showsText('Введіть назву бази')));
    expect(login.base.text, 'ТОВ Інше');
    expect(app.location, startsWith('/login'));
  });

  testWidgets('the password the administrator gave is replaced by one\'s own', (
    tester,
  ) async {
    final rpc = withLoginByName(standardRpc(), change: true);
    final app = await pumpApp(tester, rpc);
    await app.loginByName.logIn(_base, _oleg, 'secret1');
    final login = app.loginByName;
    expect(login.changePasswordNotice, isShown);
    expect(login.password.hasFocus, isTrue);

    await login.password.enterText('secret1');
    await login.repeat.enterText('secret1');
    await login.keys.enter();
    expect(
      login.password,
      showsText(
        'Новий пароль має відрізнятися від пароля, який дав адміністратор',
      ),
    );
    expect(rpc.count('auth.password.set'), 0);

    await login.password.enterText('мій-пароль');
    await login.repeat.enterText('мій-пароль');
    await login.keys.enter();
    expect(rpc.lastParams('auth.password.set'), {
      'baseId': baseId,
      'userId': olegId,
      'password': 'мій-пароль',
      'currentPassword': 'secret1',
    });
    expect(app.location, '/');
  });

  testWidgets('«Керування базами…»: the list opens with the password of the '
      'program administrator, and a chosen database is filled in', (
    tester,
  ) async {
    final rpc = withLoginByName(standardRpc());
    final app = await pumpApp(tester, rpc);
    await app.loginByName.basesButton.tap();
    _askedForNoList(rpc);
    await ServerPasswordDialogHarness.on(app.screen).enter('admin123');
    expect(rpc.lastParams('infobase.listAll'), {'serverPassword': 'admin123'});
    final bases = app.screen.first(BasesManagerHarness.kind);
    expect(bases.nameOf(baseId), showsText(_base));
    await bases.chooseButton.tap();
    final login = app.loginByName;
    expect(login.base.text, _base);
    expect(login.user.hasFocus, isTrue);
  });

  testWidgets('«Керування базами» says how the copies outside the server are '
      'doing', (tester) async {
    Future<NoticeBannerHarness> noticeOf(Map<String, Object?> offsite) async {
      final rpc = withLoginByName(standardRpc());
      final all = rpc.handlerOf('infobase.listAll')!;
      rpc.on(
        'infobase.listAll',
        (p) async => {...asJsonMap(await all(p)), 'offsite': offsite},
      );
      await tester.pumpWidget(const SizedBox());
      final app = await pumpApp(tester, rpc);
      await app.loginByName.basesButton.tap();
      await ServerPasswordDialogHarness.on(app.screen).enter('admin123');
      return app.screen.first(BasesManagerHarness.kind).offsiteNotice;
    }

    final ok = await noticeOf({
      'state': 'OK',
      'successAt': '2026-03-19T10:00:00Z',
      'everyMinutes': 60,
      'snapshots': 34,
      'bytes': 13056000,
    });
    expect(ok.tone, StatusTone.success);
    expect(ok.message, contains('надіслано 19.03.2026'));
    expect(ok, showsTextContaining('станів у сховищі: 34 · 12,4 МБ'));

    final failed = await noticeOf({
      'state': 'FAILED',
      'error': 'сховище копій не відповідає',
    });
    expect(failed.tone, StatusTone.error);
    expect(failed, showsTextContaining('сховище копій не відповідає'));
    expect(failed, showsTextContaining('ще жодного разу не надіслано'));

    final off = await noticeOf({'state': 'OFF'});
    expect(off.tone, StatusTone.warning);
    expect(off.message, 'Копії баз лежать лише на цьому сервері');
  });

  testWidgets('«Вийти й обрати іншу базу» starts from the name of the '
      'database', (tester) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      location: '/login?base=$baseId&bases=1',
      store: _remembered,
    );
    final login = app.loginByName;
    expect(login.base.text, _base);
    expect(login.base.hasFocus, isTrue);
    await login.keys.send(LogicalKeyboardKey.tab);
    expect(login.user.hasFocus, isTrue);
  });

  testWidgets('a server that began to hide its databases after the client '
      'started: the names are asked for', (tester) async {
    final rpc = withLoginByName(standardRpc());
    final hidden = rpc.handlerOf('auth.status.get')!;
    var asked = 0;
    rpc.on(
      'auth.status.get',
      (p) async => {
        ...(await hidden(p))! as Map<String, Object?>,
        if (asked++ == 0) 'loginByName': false,
      },
    );
    final app = await pumpApp(tester, rpc);
    expect(app.loginByName.base, isShown);
    expect(asked, 2);
  });

  testWidgets('the administrator copies the link to a database, and it opens '
      'the login with its name in a new browser', (tester) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final app = await pumpApp(tester, withLoginByName(standardRpc()));
    await app.loginByName.basesButton.tap();
    await ServerPasswordDialogHarness.on(app.screen).enter('admin123');
    await app.screen.first(BasesManagerHarness.kind).copyLinkButton.tap();
    final link = Uri.parse(copied.single);
    expect(link.replace(fragment: ''), Uri.parse('$testServer/#'));

    await tester.pumpWidget(const SizedBox());
    final other = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      location: link.fragment,
    );
    final login = other.loginByName;
    expect(login.base.text, _base);
    expect(login.user.text, isEmpty);
    expect(login.user.hasFocus, isTrue);
  });

  test('the link keeps the page of the program and nothing of its address', () {
    expect(
      AppRoutes.loginLink(
        Uri.parse('https://virno.example/login?semantics=1#/documents'),
        'ФОП & Ко',
      ),
      'https://virno.example/login#/login?name='
      '%D0%A4%D0%9E%D0%9F+%26+%D0%9A%D0%BE',
    );
  });

  testWidgets('a link to a database signed in to before leaves only the '
      'password, whichever was the last', (tester) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      location: '/login?name=${Uri.encodeQueryComponent(_other)}',
      store: {
        ..._remembered,
        AuthStoreKeys.recentBases(testServer): _two,
        AuthStoreKeys.baseName(testServer, 'other'): _other,
        AuthStoreKeys.userName(testServer, 'other'): 'Ірина',
      },
    );
    final login = app.loginByName;
    expect(login.base.text, _other);
    expect(login.user.text, 'Ірина');
    expect(login.password.hasFocus, isTrue);
  });

  testWidgets('a link does not suggest the user of another database', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      withLoginByName(standardRpc()),
      location: '/login?name=${Uri.encodeQueryComponent('ТОВ Нове')}',
      store: _remembered,
    );
    expect(app.loginByName.base.text, 'ТОВ Нове');
    expect(app.loginByName.user.text, isEmpty);
  });

  testWidgets('a signed-in browser: a link to the open database enters it, a '
      'link to another one asks for its login', (tester) async {
    Future<TestApp> open(String name) async {
      await tester.pumpWidget(const SizedBox());
      return pumpApp(
        tester,
        withLoginByName(standardRpc(), signedIn: true),
        location: '/login?name=${Uri.encodeQueryComponent(name)}',
        store: _remembered,
      );
    }

    expect((await open(_base)).location, '/');
    final other = await open(_other);
    expect(other.location, startsWith('/login'));
    expect(other.loginByName.base.text, _other);
    expect(other.loginByName.user.text, isEmpty);
  });
}
