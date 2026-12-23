// Tests choosing another database on the login screen after «Вийти й обрати
// іншу базу». After «Відкрити» on another database, the first calls must not go
// with the organization of the previous database: they would get «Організацію
// не знайдено», and the screen would recover only when the organizations of the
// new database arrived. The active organization is keyed by the database of the
// token (`activeOrganizationProvider`, `core/session.dart`): the organization
// of the new database loads without any value, so no call of the new session
// carries the previous one.
import 'dart:convert';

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

/// Two databases of one server, each with its own organization: [_baseA] has
/// [orgId], [_baseB] has [org2Id]. The database of the session is the one of
/// the last login (the token is a header the fake does not see). The
/// organizations arrive after a while, as over the network, so the screen of
/// the new database is built before them.
FakeRpc _twoBases() {
  // Signed in to А with the token the client keeps.
  String? current = _baseA;
  JsonMap session(String base) => {
    'id': 'sess-$base',
    'base': {'id': base, 'name': base == _baseA ? 'База А' : 'База Б'},
    'user': {'id': annaId, 'name': 'Анна Коваль', 'hasPassword': true},
    'since': '2026-10-30T08:00:00.000Z',
  };
  final rpc = standardRpc()
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..onValue('ui.prefs.set', {'ok': true})
    ..onValue('doc.list', {'items': <Object?>[], 'total': 0})
    ..onValue('infobase.list', {
      'bases': [
        {'id': _baseA, 'name': 'База А'},
        {'id': _baseB, 'name': 'База Б'},
      ],
    })
    ..on(
      'auth.status.get',
      (_) => {
        'mode': 'required',
        'authenticated': current != null,
        if (current case final base?) 'session': session(base),
        'lastBase': _baseA,
        'network': {'enabled': false, 'local': true},
      },
    )
    ..on(
      'auth.user.list',
      (p) => {
        'base': {'id': p['baseId'], 'name': 'База'},
        'needsFirstUser': false,
        'users': [userJson(annaId, 'Анна Коваль', hasPassword: true)],
      },
    )
    ..on('auth.login', (p) {
      final base = current = p['baseId'].toString();
      return {'token': '$base.secret', 'session': session(base)};
    })
    ..on('auth.logout', (_) {
      current = null;
      return {'ok': true};
    });
  final catalogs = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) async {
    if (p['type'] != 'organization') return catalogs(p);
    final own = current == _baseB ? organizations[1] : organizations[0];
    await Future<void>.delayed(const Duration(milliseconds: 300));
    return page([own]);
  });
  return rpc;
}

/// The organizations have come and the screen settled.
Future<void> _loaded(WidgetTester tester) async {
  for (var i = 0; i < 4; i++) {
    await tester.pump(const Duration(milliseconds: 200));
  }
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('after the login of another base no call carries the '
      'organization of the previous one', (tester) async {
    final rpc = _twoBases();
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
    // Signed in to А: its organization is the active one.
    expect(app.shell.topBar.organization.text, contains('Приклад Трейд'));

    final from = rpc.calls.length;
    await app.harness(BasePageHarness.kind).leaveButton.tap();
    await _loaded(tester);
    final bases = app.harness(BasesManagerHarness.kind);
    await bases.select(_baseB);
    await bases.chooseButton.tap();
    await _loaded(tester);
    // The login of Б takes Анна's password (no silent login).
    await app.login.password.enterText('secret1');
    await app.login.keys.enter();
    await _loaded(tester);

    // The calls of the new session: after its login (what went between the
    // logout of А and the login of Б had no token, the server refused it).
    final calls = rpc.calls.sublist(from);
    final after = calls.sublist(
      calls.indexWhere((c) => c.method == 'auth.login'),
    );
    final withOldOrg = [
      for (final c in after)
        if (jsonEncode(c.params).contains(orgId)) c,
    ];
    expect(withOldOrg, isEmpty);
    // The new database works with its own organization.
    expect(app.shell.topBar.organization.text, contains('ФОП Петренко'));
    expect(
      after.any((c) => jsonEncode(c.params).contains(org2Id)),
      isTrue,
      reason: '$after',
    );
  });
}
