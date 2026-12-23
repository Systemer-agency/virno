// Tests choosing another database on the login screen after «Вийти й обрати
// іншу базу». «Відкрити» on another database must not lead to the login screen:
// neither that of the new database with «Вхід не виконано. Увійдіть у базу»,
// nor that of the previous one, which asks for its password again and returns
// to the list, while the client has in fact entered the new database. The
// switch changes the token of the client: the calls made in between go without
// one (or with the token of the session just ended) and the server answers them
// 1007. Such an answer says nothing about the session the client is in: only a
// 1007 of a call that went with the token of the client's session ends it
// (`AuthController._onAuthLost`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/auth/auth_controller.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../bases_manager/bases_manager_harness.dart';
import 'base_page_harness.dart';

const _baseA = 'baza-a-1111';
const _baseB = 'baza-b-2222';

/// Two databases of one server, each with its own organization and with Анна in
/// both; in [_baseB] she has a password («secret1») if [bHasPassword]. The
/// server knows the database of a call by its token, as `ledgerd` does: a call
/// without a token answers 1007 `NOT_LOGGED_IN`, one with the token of an ended
/// session answers 1007 `SESSION_ENDED`. The organizations arrive after
/// [orgDelay], the users of a database after [usersDelay].
FakeRpc _server({
  bool bHasPassword = true,
  Duration orgDelay = const Duration(milliseconds: 300),
  Duration usersDelay = Duration.zero,
}) {
  // Анна is signed in to А.
  final open = <String>{'$_baseA.secret'};
  late final FakeRpc rpc;
  String? tokenNow() => rpc.tokenOf?.call();
  String? baseOf(String? token) =>
      token == null || !open.contains(token) ? null : token.split('.').first;
  void check(String? token) {
    if (token == null) throw auth1007();
    if (!open.contains(token)) throw auth1007('SESSION_ENDED');
  }

  JsonMap session(String base) => {
    'id': 'sess-$base',
    'base': {'id': base, 'name': base == _baseA ? 'База А' : 'База Б'},
    'user': {
      'id': annaId,
      'name': 'Анна Коваль',
      'hasPassword': base == _baseB && bHasPassword,
    },
    'since': '2026-10-30T08:00:00.000Z',
  };
  rpc = standardRpc()
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..onValue('ui.prefs.set', {'ok': true})
    ..onValue('doc.list', {'items': <Object?>[], 'total': 0})
    ..onValue('infobase.list', {
      'bases': [
        {'id': _baseA, 'name': 'База А'},
        {'id': _baseB, 'name': 'База Б'},
      ],
    })
    ..on('auth.status.get', (_) {
      final base = baseOf(tokenNow());
      return {
        'mode': 'required',
        'authenticated': base != null,
        if (base != null) 'session': session(base),
        'lastBase': _baseA,
        'network': {'enabled': false, 'local': true},
      };
    })
    ..on('auth.user.list', (p) async {
      await Future<void>.delayed(usersDelay);
      final base = p['baseId'].toString();
      return {
        'base': {'id': base, 'name': 'База'},
        'needsFirstUser': false,
        'users': [
          userJson(
            annaId,
            'Анна Коваль',
            hasPassword: base == _baseB && bHasPassword,
          ),
        ],
      };
    })
    ..on('auth.login', (p) {
      final base = p['baseId'].toString();
      final token = '$base.secret';
      open.add(token);
      return {'token': token, 'session': session(base)};
    })
    ..on('auth.logout', (_) {
      open.remove(tokenNow());
      return {'ok': true};
    });
  final catalogs = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) async {
    final token = tokenNow();
    if (p['type'] != 'organization') return catalogs(p);
    await Future<void>.delayed(orgDelay);
    check(token);
    final own = baseOf(token) == _baseB ? organizations[1] : organizations[0];
    return page([own]);
  });
  return rpc;
}

/// The calls have come and the screen settled.
Future<void> _loaded(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 200));
  }
  await tester.pumpAndSettle();
}

/// Signed in to А (its token stored), on «Ця база».
Future<TestApp> _signedInToA(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: '/admin/base',
    store: {
      'session.period': '2026-03',
      AuthStoreKeys.lastBase(testServer): _baseA,
      AuthStoreKeys.token(testServer, _baseA): '$_baseA.secret',
      AuthStoreKeys.lastUser(testServer, _baseA): annaId,
      AuthStoreKeys.lastUser(testServer, _baseB): annaId,
    },
  );
  await _loaded(tester);
  expect(app.location, '/admin/base');
  return app;
}

/// Uses «Вийти й обрати іншу базу» of «Ця база», then picks database [id] in
/// the list of the login screen, which shows the login form of [id].
Future<void> _choose(TestApp app, String id) async {
  await app.harness(BasePageHarness.kind).leaveButton.tap();
  await _loaded(app.tester);
  final bases = app.harness(BasesManagerHarness.kind);
  await bases.select(id);
  await bases.chooseButton.tap();
  await _loaded(app.tester);
}

/// Uses «Вийти й обрати іншу базу», picks database [id] in the list of the
/// login screen and signs in to it with Анна's password (no silent login).
Future<void> _open(TestApp app, String id) async {
  await _choose(app, id);
  await app.login.password.enterText('secret1');
  await app.login.keys.enter();
  await _loaded(app.tester);
}

void main() {
  testWidgets('another base: a 1007 of a call made during the '
      'switch without a token does not end the new session', (tester) async {
    // The organizations requested without a token while the users of Б are
    // loading are answered after the client has entered Б.
    final rpc = _server(
      orgDelay: const Duration(milliseconds: 300),
      usersDelay: const Duration(milliseconds: 50),
    );
    final app = await _signedInToA(tester, rpc);

    await _open(app, _baseB);

    expect(app.location, '/');
    expect(app.shell.topBar.organization.text, contains('ФОП Петренко'));
    expect(
      app.store.getString(AuthStoreKeys.token(testServer, _baseB)),
      '$_baseB.secret',
    );
  });

  testWidgets('another base: a 1007 that comes in the middle of '
      'the switch does not send the client to the login of the previous '
      'base', (tester) async {
    final rpc = _server(
      orgDelay: const Duration(milliseconds: 100),
      usersDelay: const Duration(milliseconds: 500),
    );
    final app = await _signedInToA(tester, rpc);

    await _open(app, _baseB);

    expect(app.location, '/');
    expect(app.shell.topBar.organization.text, contains('ФОП Петренко'));
  });

  testWidgets('another base with a password: the login of that base, '
      'without a message', (tester) async {
    final rpc = _server(bHasPassword: true);
    final app = await _signedInToA(tester, rpc);

    await _choose(app, _baseB);

    expect(Uri.parse(app.location).path, '/login');
    expect(app.login.baseList.value, 'База Б');
    expect(app.login.message, isNotShown);
    expect(app.login.password, isShown);
  });

  testWidgets('a 1007 of a call with the token of the session still ends '
      'it', (tester) async {
    final rpc = _server();
    final app = await _signedInToA(tester, rpc);
    await _open(app, _baseB);
    expect(app.location, '/');

    // The session of Б ended on the server (another user ended it).
    rpc.on('auth.logout', (_) => {'ok': true});
    rpc.onError(
      'catalog.list',
      auth1007('SESSION_ENDED', 'ENDED_BY', 'Олег Петренко'),
    );
    await expectLater(
      rpc.call('catalog.list', {'type': 'counterparty'}),
      throwsA(anything),
    );
    await tester.pumpAndSettle();

    final at = Uri.parse(app.location);
    expect(at.path, '/login');
    expect(at.queryParameters['base'], _baseB);
    expect(app.login.message, isShown);
  });
}
