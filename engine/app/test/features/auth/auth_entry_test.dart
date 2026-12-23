// Tests the way into the program that a module of an edition gives
// (`auth.entry`, lib/features/auth/auth_slots.dart): on a server whose
// extension it serves (`auth.status.get` → `extensions`) the login asks it at
// the start and when a session ends; it opens a session, keeps the one the
// client holds, or shows its screen instead of the login screen. On any other
// server the login is just the login screen. The program itself adds no entry.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/auth/auth_models.dart';
import 'package:oblik/features/auth/auth_slots.dart';
import 'package:oblik/modules.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';
import '../../support/test_app.dart';

/// A fake server of the `probe` extension: a token is `<n>.secret`; [ended]
/// holds the tokens whose sessions it ended; with [refuse], `probe.enter`
/// rejects.
class _Server {
  _Server({this.extension = true, this.refuse = false}) {
    rpc = standardRpc()
      ..onValue('ui.prefs.get', const <String, Object?>{})
      ..on('auth.status.get', (_) {
        final token = rpc.tokenOf?.call();
        final open = token != null && !ended.contains(token);
        return {
          'mode': 'required',
          'authenticated': open,
          if (open) 'session': sessionJson(annaId, 'Анна Коваль'),
          'lastBase': null,
          'network': {'enabled': false, 'local': false},
          'bugReportWithoutLogin': false,
          if (extension)
            'extensions': {
              'probe': {'greeting': 'Вітаємо'},
            },
        };
      })
      ..on('probe.enter', (_) {
        if (refuse) {
          throw const RpcException(
            code: RpcErrorCode.businessRule,
            message: 'Проба не впускає',
          );
        }
        entered++;
        return {
          'token': '$entered.secret',
          'session': sessionJson(annaId, 'Анна Коваль'),
        };
      })
      ..on('auth.logout', (_) => {'ok': true});
    final docs = rpc.handlerOf('doc.list');
    rpc.on('doc.list', (p) async {
      final token = rpc.tokenOf?.call();
      if (token != null && ended.contains(token)) {
        throw auth1007('SESSION_ENDED', 'BASE_DELETE');
      }
      return docs == null ? {'items': <Object?>[], 'total': 0} : docs(p);
    });
  }

  late final FakeRpc rpc;
  final bool extension;
  final bool refuse;
  int entered = 0;
  final ended = <String>{};

  /// What the entry was asked with: whether the client held a session, why
  /// it ended.
  final calls = <(bool, String?)>[];
}

/// The module of the probe: enters at the start, shows its screen after a
/// session ended.
ClientModule _probe(_Server server) => ClientModule(
  'probe',
  label: 'Проба',
  contributes: [
    authEntry.add(
      AuthEntry(
        id: 'probe',
        serves: (status) => status.extension('probe') != null,
        start: (call) {
          server.calls.add((call.holding, call.ended));
          if (call.ended != null) return const AuthEntryScreen();
          if (call.holding) return const AuthEntryKeep();
          return AuthEntryOpen(() async {
            final r = await call.ref.read(rpcProvider).call('probe.enter');
            return AuthSession.fromJson(asJsonMap(r));
          });
        },
        screen: (context, auth) => Scaffold(
          body: Text(
            '${auth.status?.extension('probe')?['greeting']}: '
            '${auth.message ?? 'оберіть'}',
          ),
        ),
      ),
    ),
  ],
);

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 5; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('the entry opens the session at the start', (tester) async {
    final server = _Server();
    final app = await pumpApp(
      tester,
      server.rpc,
      modules: [...clientModules, _probe(server)],
    );
    await _settle(tester);

    expect(server.entered, 1);
    expect(server.calls, [(false, null)]);
    expect(app.location, '/');
    expect(
      app.container.read(authProvider).phase,
      AuthPhase.signedIn,
      reason: 'the session the entry opened is the client\'s',
    );
  });

  testWidgets('a refusal of the entry — its screen with the reason', (
    tester,
  ) async {
    final server = _Server(refuse: true);
    final app = await pumpApp(
      tester,
      server.rpc,
      modules: [...clientModules, _probe(server)],
    );
    await _settle(tester);

    expect(app.screen, showsText('Вітаємо: Проба не впускає'));
  });

  testWidgets('a session that ended — the entry is asked why, its screen '
      'stays; the screen opens a session through the login', (tester) async {
    final server = _Server();
    final app = await pumpApp(
      tester,
      server.rpc,
      modules: [...clientModules, _probe(server)],
    );
    await _settle(tester);

    server.ended.add('1.secret');
    try {
      await app.container.read(rpcProvider).call('doc.list', {'limit': 1});
    } on RpcException {
      // This is the 1007 of the ended session; the client goes on by itself.
    }
    await _settle(tester);

    expect(server.calls.last.$2, isNotNull);
    expect(app.screen, showsTextContaining('Вітаємо: '));
    expect(app.container.read(authProvider).phase, AuthPhase.signedOut);

    await app.container.read(authProvider.notifier).enterWith(() async {
      final r = await app.container.read(rpcProvider).call('probe.enter');
      return AuthSession.fromJson(asJsonMap(r));
    });
    await _settle(tester);

    expect(server.entered, 2);
    expect(app.container.read(authProvider).phase, AuthPhase.signedIn);
  });

  testWidgets('a server without the extension — the login screen; the '
      'entry is never asked', (tester) async {
    final server = _Server(extension: false);
    final app = await pumpApp(
      tester,
      server.rpc,
      modules: [...clientModules, _probe(server)],
    );
    await _settle(tester);

    expect(server.calls, isEmpty);
    expect(server.entered, 0);
    expect(app.location, startsWith('/login'));
  });

  test('the program adds no way into itself', () {
    expect(ActiveModules(clientModules).of(authEntry), isEmpty);
  });
}
