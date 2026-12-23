// The local `ledgerd` of the desktop build: the address line it prints, where
// it is looked for, one start for the whole window and a retry after a failure,
// and the access token for local clients, which it gives to this window only.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/local_backend/local_backend.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';

void main() {
  group('parseLocalBackendEvent', () {
    test('listening: this window started the server', () {
      final e = parseLocalBackendEvent(
        '{"event":"listening","url":"http://127.0.0.1:17380/"}',
      )!;
      expect(e.url, Uri.parse('http://127.0.0.1:17380'));
      expect(e.owned, isTrue);
    });

    test('alreadyRunning: another instance serves the data directory', () {
      final e = parseLocalBackendEvent(
        '{"event":"alreadyRunning","url":"http://127.0.0.1:17381/"}',
      )!;
      expect(e.url, Uri.parse('http://127.0.0.1:17381'));
      expect(e.owned, isFalse);
    });

    test('the access token of the local clients comes with the address', () {
      final token = 'A' * 43;
      for (final event in ['listening', 'alreadyRunning']) {
        final e = parseLocalBackendEvent(
          '{"event":"$event","url":"http://127.0.0.1:17380/","localToken":"$token"}',
        )!;
        expect(e.localToken, token, reason: event);
      }
      // An older ledgerd has none; text that is not a token is not accepted.
      expect(
        parseLocalBackendEvent(
          '{"event":"listening","url":"http://127.0.0.1:17380/"}',
        )!.localToken,
        isNull,
      );
      expect(
        parseLocalBackendEvent(
          '{"event":"listening","url":"http://127.0.0.1:17380/","localToken":"x"}',
        )!.localToken,
        isNull,
      );
    });

    test('the banner, log lines and other events are skipped', () {
      for (final line in [
        '================================================================',
        '  chekchek 0.6.1 запущено: http://127.0.0.1:17380/',
        '{"event":"other","url":"http://127.0.0.1:17380/"}',
        '{"event":"listening"}',
        '{"event":"listening","url":"не адреса"}',
        '{broken',
      ]) {
        expect(parseLocalBackendEvent(line), isNull, reason: line);
      }
    });
  });

  group('ledgerdCandidates', () {
    test('Linux: next to the client, then the parent folder', () {
      expect(ledgerdCandidates('/home/alice/oblik/oblik', windows: false), [
        '/home/alice/oblik/ledgerd',
        '/home/alice/ledgerd',
      ]);
    });

    test(
      'Windows: ledgerd.exe next to chekchek.exe, then the parent folder',
      () {
        expect(
          ledgerdCandidates(
            r'C:\Users\alice\chekchek\chekchek.exe',
            windows: true,
          ),
          [
            r'C:\Users\alice\chekchek\ledgerd.exe',
            r'C:\Users\alice\ledgerd.exe',
          ],
        );
      },
    );

    test('macOS: also Contents/Resources of the app bundle', () {
      expect(
        ledgerdCandidates(
          '/Applications/chekchek.app/Contents/MacOS/chekchek',
          windows: false,
          macos: true,
        ),
        [
          '/Applications/chekchek.app/Contents/MacOS/ledgerd',
          '/Applications/chekchek.app/Contents/Resources/ledgerd',
          '/Applications/chekchek.app/Contents/ledgerd',
        ],
      );
    });
  });

  group('LocalBackendController', () {
    test('starts once for the whole window', () async {
      var starts = 0;
      final c = LocalBackendController(
        starter: () async {
          starts++;
          return LocalBackendRunning(
            Uri.parse('http://127.0.0.1:17380'),
            owned: true,
          );
        },
      );
      final both = await Future.wait([c.ensureStarted(), c.ensureStarted()]);
      await c.ensureStarted();
      expect(starts, 1);
      expect(both.every((r) => r is LocalBackendRunning), isTrue);
      expect(c.running?.url, Uri.parse('http://127.0.0.1:17380'));
    });

    test('a failed start is retried', () async {
      var starts = 0;
      final c = LocalBackendController(
        starter: () async => ++starts == 1
            ? const LocalBackendFailed('не відповів')
            : LocalBackendRunning(
                Uri.parse('http://127.0.0.1:17380'),
                owned: false,
              ),
      );
      expect(await c.ensureStarted(), isA<LocalBackendFailed>());
      expect(c.running, isNull);
      expect(await c.ensureStarted(), isA<LocalBackendRunning>());
      expect(starts, 2);
    });
  });

  group('localTokenProvider', () {
    // The access token of the local clients is sent only to the local server
    // that issued it (engine/crates/server/src/local_token.rs).
    final token = 'A' * 43;

    Future<ProviderContainer> desktop({String? saved}) async {
      final store = MemoryKeyValueStore();
      if (saved != null) await store.setString(StoreKeys.serverUrl, saved);
      final local = LocalBackendController(
        starter: () async => LocalBackendRunning(
          Uri.parse('http://127.0.0.1:17380'),
          owned: true,
          localToken: token,
        ),
      );
      await local.ensureStarted();
      final c = ProviderContainer(
        overrides: [
          keyValueStoreProvider.overrideWithValue(store),
          localBackendProvider.overrideWithValue(local),
        ],
      );
      addTearDown(c.dispose);
      return c;
    }

    test('the window sends it to the ledgerd it started', () async {
      final c = await desktop();
      expect(c.read(localTokenProvider), token);
    });

    test('never to a remote server saved in the settings', () async {
      final c = await desktop(saved: 'http://192.0.2.7:17380');
      expect(c.read(serverUrlProvider), Uri.parse('http://192.0.2.7:17380'));
      expect(c.read(localTokenProvider), isNull);
    });

    test('a client without a local server has none', () {
      final c = ProviderContainer();
      addTearDown(c.dispose);
      expect(c.read(localTokenProvider), isNull);
    });
  });
}
