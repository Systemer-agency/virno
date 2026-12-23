// The desktop build is not served by the server it works with, so at startup it
// compares its own build with the server's, not only builds of one session. A
// server of a later release marks it outdated immediately; the web client,
// served by that very server, does not compare this way.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/client_update.dart';

ProviderContainer _container({
  required ClientUpdateKind kind,
  required String client,
  required String server,
}) {
  final c = ProviderContainer(
    overrides: [
      clientUpdateKindProvider.overrideWithValue(kind),
      clientBuildProvider.overrideWithValue(client),
      serverBuildFetcherProvider.overrideWithValue(() async => server),
    ],
  );
  addTearDown(c.dispose);
  return c;
}

Future<bool> _outdatedAtStart({
  ClientUpdateKind kind = ClientUpdateKind.install,
  required String client,
  required String server,
}) async {
  final c = _container(kind: kind, client: client, server: server);
  await c.read(clientUpdateProvider.notifier).check();
  return c.read(clientUpdateProvider);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('the place of a build in the releases, from its git describe', () {
    expect(releaseOrder('v0.18.0'), [0, 18, 0, 0]);
    expect(releaseOrder('v0.18.0-56-gcf63117fb'), [0, 18, 0, 56]);
    expect(releaseOrder('v0.18.0-56-gcf63117fb-dirty'), [0, 18, 0, 56]);
    expect(releaseOrder('cf63117fb'), isNull);
    expect(releaseOrder('nogit'), isNull);
    expect(releaseOrder(''), isNull);
  });

  test('the server is newer: a later version, or more commits of the same', () {
    bool newer(String server, String client) =>
        serverIsNewer(server: server, client: client);
    expect(newer('0.19.0 v0.19.0 2026-12-10', 'v0.18.0'), isTrue);
    expect(newer('0.18.0 v0.18.0-3-gabc 2026-12-03', 'v0.18.0'), isTrue);
    expect(newer('0.18.0 v0.18.0 2026-12-01', 'v0.18.0'), isFalse);
    expect(newer('0.17.0 v0.17.0 2026-11-20', 'v0.18.0'), isFalse);
    // A development build names no release, so there is nothing to say.
    expect(newer('0.19.0 v0.19.0 2026-12-10', ''), isFalse);
    expect(newer('0.19.0 cf63117fb 2026-12-10', 'v0.18.0'), isFalse);
    expect(newer('0.19.0', 'v0.18.0'), isFalse);
  });

  test('the desktop build is outdated at the start when the server runs a '
      'later release', () async {
    expect(
      await _outdatedAtStart(
        client: 'v0.18.0',
        server: '0.19.0 v0.19.0 2026-12-10',
      ),
      isTrue,
    );
    expect(
      await _outdatedAtStart(
        client: 'v0.18.0',
        server: '0.18.0 v0.18.0 2026-12-01',
      ),
      isFalse,
    );
    // An older server: the banner would say the opposite of the truth.
    expect(
      await _outdatedAtStart(
        client: 'v0.18.0',
        server: '0.17.0 v0.17.0 2026-11-20',
      ),
      isFalse,
    );
  });

  test('the web client does not compare its build at the start: the server '
      'served it', () async {
    expect(
      await _outdatedAtStart(
        kind: ClientUpdateKind.reload,
        client: 'v0.18.0',
        server: '0.19.0 v0.19.0 2026-12-10',
      ),
      isFalse,
    );
  });
}
