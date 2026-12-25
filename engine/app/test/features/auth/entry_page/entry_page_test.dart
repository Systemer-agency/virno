// Tests the entry page of the server (lib/features/auth/entry_page): a server
// that names one (`auth.status.get` → `extensions.<code>.entryPage`) signs
// people in on its own page. The client takes the session that page left, goes
// there without one, and never follows an address outside the server.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/auth/auth_models.dart';
import 'package:oblik/features/auth/entry_page/entry_browser.dart';
import 'package:oblik/features/auth/entry_page/entry_page.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import 'entry_page_harness.dart';

class _Browser implements EntryBrowser {
  _Browser([this.handed]);

  String? handed;
  final opened = <String>[];

  @override
  String? take(String key) {
    expect(key, 'virno.session');
    final value = handed;
    handed = null;
    return value;
  }

  @override
  void open(String address) => opened.add(address);
}

final _login = jsonEncode({
  'token': 'copy.secret',
  'session': sessionJson(annaId, 'Анна Коваль'),
  'shared': false,
});

/// A server whose sessions are the tokens of [open].
FakeRpc _server(Set<String> open) {
  late final FakeRpc rpc;
  rpc = standardRpc()
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('auth.logout', (_) => {'ok': true})
    ..on('auth.status.get', (_) {
      final holds = open.contains(rpc.tokenOf?.call());
      return {
        'mode': 'required',
        'authenticated': holds,
        if (holds) 'session': sessionJson(annaId, 'Анна Коваль'),
        'lastBase': null,
        'network': {'enabled': false, 'local': false},
        'bugReportWithoutLogin': false,
        'loginByName': true,
        'extensions': {
          'guest': {'entryPage': '/'},
        },
      };
    });
  final docs = rpc.handlerOf('doc.list');
  rpc.on('doc.list', (p) async {
    if (!open.contains(rpc.tokenOf?.call())) {
      throw auth1007('SESSION_ENDED', 'BASE_DELETE');
    }
    return docs == null ? {'items': <Object?>[], 'total': 0} : docs(p);
  });
  return rpc;
}

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 5; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

AuthStatus _status(Object? page) => AuthStatus.fromJson({
  'mode': 'required',
  'authenticated': false,
  'extensions': {
    'guest': {'entryPage': page},
  },
});

void main() {
  testWidgets('without a session the client goes to the entry page', (
    tester,
  ) async {
    final browser = _Browser();
    final app = await pumpApp(
      tester,
      _server({}),
      overrides: [
        entryPageShownProvider.overrideWithValue(true),
        entryBrowserProvider.overrideWithValue(browser),
      ],
    );
    await _settle(tester);
    expect(browser.opened, ['/?out']);
    await app.harness(EntryPageRedirectHarness.kind).go();
    expect(browser.opened, ['/?out', '/?out']);
  });

  testWidgets('the address of the login screen leads there too', (
    tester,
  ) async {
    final browser = _Browser();
    await pumpApp(
      tester,
      _server({}),
      location: '/login',
      overrides: [
        entryPageShownProvider.overrideWithValue(true),
        entryBrowserProvider.overrideWithValue(browser),
      ],
    );
    await _settle(tester);
    expect(browser.opened, ['/?out']);
  });

  testWidgets('the session the page left is taken; when it ends, the page '
      'opens and says so', (tester) async {
    final browser = _Browser(_login);
    final open = {'copy.secret'};
    final app = await pumpApp(
      tester,
      _server(open),
      overrides: [
        entryPageShownProvider.overrideWithValue(true),
        entryBrowserProvider.overrideWithValue(browser),
      ],
    );
    await _settle(tester);
    expect(app.container.read(authProvider).phase, AuthPhase.signedIn);
    expect(browser.opened, isEmpty);

    open.clear();
    try {
      await app.container.read(rpcProvider).call('doc.list', {'limit': 1});
    } on RpcException {
      // This is the 1007 of the ended session.
    }
    await _settle(tester);
    expect(browser.opened, ['/?ended']);
  });

  testWidgets('«Вийти» opens the page without a word', (tester) async {
    final browser = _Browser(_login);
    final app = await pumpApp(
      tester,
      _server({'copy.secret'}),
      overrides: [
        entryPageShownProvider.overrideWithValue(true),
        entryBrowserProvider.overrideWithValue(browser),
      ],
    );
    await _settle(tester);
    await app.container.read(authProvider.notifier).logout();
    await _settle(tester);
    expect(browser.opened, ['/?out']);
  });

  testWidgets('the desktop window has no such page: the login screen', (
    tester,
  ) async {
    final browser = _Browser(_login);
    final app = await pumpApp(
      tester,
      _server({}),
      overrides: [entryBrowserProvider.overrideWithValue(browser)],
    );
    await tester.pumpAndSettle();
    expect(browser.opened, isEmpty);
    expect(app.location, startsWith('/login'));
  });

  test('only a path of the same address is an entry page', () {
    expect(entryPageOf(_status('/')), '/');
    expect(entryPageOf(_status('/demo/')), '/demo/');
    for (final bad in [
      'https://example.com/',
      '//example.com',
      r'/\example.com',
      'javascript:alert(1)',
      '',
      null,
      7,
    ]) {
      expect(entryPageOf(_status(bad)), isNull, reason: '$bad');
    }
  });
}
