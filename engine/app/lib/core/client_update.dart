/// A browser tab keeps running the web client it loaded. When `ledgerd` is
/// replaced by a new version and restarted, the tab keeps polling it and would
/// keep the old interface. So the client remembers the build of the server it
/// was loaded from and compares it with the build that answers now: in every
/// answer of the poll (`changes.since {build}`) and in `GET /health` on «сервер
/// міг змінитися». A different build means the server serves another client,
/// and the shell offers to reload the page.
///
/// The build is requested again when the app returns to the foreground
/// (`AppLifecycleState.resumed`), because an installed web app on iOS stays
/// suspended with its old code for a long time.
///
/// This works the same in a browser tab, in the window of an installed web app
/// and in the desktop build; only the way to get the new client differs
/// ([ClientUpdateKind]): the web client reloads itself, while the desktop build
/// has to be updated as a program.
///
/// The desktop build is not served by the server it works with, so it also
/// compares at startup: its own build ([clientBuildProvider], the `OBLIK_BUILD`
/// of the release) with that of the first answer, since a remote server saved
/// in the settings may already run a newer release ([serverIsNewer]). The web
/// client comes from that very server, so the first answer is its own build.
library;

import 'dart:async';
import 'dart:convert';

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:http/http.dart' as http;

import 'config/server_config.dart';
import 'diagnostics/client_diagnostics.dart';
import 'providers.dart';
import 'ui/url_opener.dart';

/// `version build` of the server that answers now, or `null` when it does
/// not answer.
typedef ServerBuildFetcher = Future<String?> Function();

/// How the running client gets a new version of itself.
enum ClientUpdateKind {
  /// The web client (a browser tab or the window of an installed web app): it
  /// reloads itself from the server («Оновити»).
  reload,

  /// The desktop build: there is nothing to reload; the program itself is
  /// updated.
  install,
}

/// The kind of this client: the desktop build installs, the web client
/// reloads. Tests override it.
final clientUpdateKindProvider = Provider<ClientUpdateKind>(
  (ref) =>
      ServerConfig.desktop ? ClientUpdateKind.install : ClientUpdateKind.reload,
);

/// The build of this client (`--dart-define=OBLIK_BUILD=…`, the same
/// `git describe` the release gives the server); empty in a development build.
/// Tests override it.
final clientBuildProvider = Provider<String>((ref) => clientBuild);

/// A build's position in the release history, taken from its `git describe`:
/// `v0.18.0-56-gcf63117fb` → `[0, 18, 0, 56]`, `v0.18.0` → `[0, 18, 0, 0]`;
/// `null` if it names no release (a bare hash, `nogit`, empty).
List<int>? releaseOrder(String describe) {
  final m = RegExp(r'(\d+)\.(\d+)\.(\d+)(?:-(\d+)-g[0-9a-f]+)?(?:-dirty)?$')
      .firstMatch(describe.trim());
  if (m == null) return null;
  return [for (var i = 1; i <= 4; i++) int.parse(m.group(i) ?? '0')];
}

/// Whether the server [server] (`version build date` of [ServerBuildFetcher])
/// runs a later release than the client build [client]: a later version, or the
/// same one with more commits. `false` if a build names no release.
bool serverIsNewer({required String server, required String client}) {
  final parts = server.split(' ');
  if (parts.length < 2) return false;
  final theirs = releaseOrder(parts[1]);
  final ours = releaseOrder(client);
  if (theirs == null || ours == null) return false;
  for (var i = 0; i < theirs.length; i++) {
    if (theirs[i] != ours[i]) return theirs[i] > ours[i];
  }
  return false;
}

/// Queries `GET /health` of the server the client works with, for the embedded
/// web client (served by `ledgerd` itself) and the desktop build. A separate
/// development web build has no server page to reload, so this is `null` and
/// nothing is offered.
final serverBuildFetcherProvider = Provider<ServerBuildFetcher?>((ref) {
  if (!ServerConfig.embedded && !ServerConfig.desktop) return null;
  final client = ref.watch(httpClientProvider);
  final base = ref.watch(serverUrlProvider);
  return () => fetchServerBuild(client, base);
});

/// Reloads the web client from the server, both in a browser tab and in the
/// window of an installed web app: «Оновити» calls it, so no browser button is
/// needed (the desktop build has nothing to reload). Tests override it.
final pageReloaderProvider = Provider<void Function()>((ref) => reloadPage);

/// Returns `version build` from `GET /health` of [base] (a server build is its
/// `git describe` and the date, `v0.18.0 2026-12-01`); `null` on any failure.
Future<String?> fetchServerBuild(http.Client client, Uri base) async {
  try {
    final response = await client
        .get(base.replace(path: '/health'))
        .timeout(const Duration(seconds: 10));
    if (response.statusCode != 200) return null;
    final body = jsonDecode(response.body);
    if (body is! Map) return null;
    final version = body['version'];
    final build = body['build'];
    if (version is! String || build is! String) return null;
    return '$version $build';
  } on Object {
    return null;
  }
}

/// Whether the server now serves a newer client than the one running.
final clientUpdateProvider = NotifierProvider<ClientUpdateNotifier, bool>(
  ClientUpdateNotifier.new,
);

class ClientUpdateNotifier extends Notifier<bool> {
  /// The build of the server the page was loaded from (`GET /health`).
  String? _loaded;

  /// The first build the poll reported. It is the same server in another
  /// format, so it is never compared with [_loaded].
  String? _polled;

  @override
  bool build() {
    ref.listen(serverBuildProvider, (_, next) {
      if (next.value case final build?) _observe(build);
    });
    // Back in front (a suspended web app, another window): ask again.
    final binding = WidgetsBinding.instance;
    final lifecycle = _ResumeObserver(binding.lifecycleState, () {
      unawaited(check());
    });
    binding.addObserver(lifecycle);
    ref.onDispose(() => binding.removeObserver(lifecycle));
    return false;
  }

  /// Asks the server for its build: the first answer is the build the page was
  /// loaded from, and a different later one marks the client outdated. The
  /// desktop build also compares the first answer with its own build: a server
  /// of a later release marks it outdated immediately.
  Future<void> check() async {
    final fetch = ref.read(serverBuildFetcherProvider);
    if (fetch == null || state) return;
    final current = await fetch();
    if (current == null || !ref.mounted) return;
    final loaded = _loaded;
    if (loaded == null) {
      _loaded = current;
      if (ref.read(clientUpdateKindProvider) == ClientUpdateKind.install &&
          serverIsNewer(
            server: current,
            client: ref.read(clientBuildProvider),
          )) {
        state = true;
      }
    } else if (current != loaded) {
      state = true;
    }
  }

  /// Handles the build in a poll answer: the first one is the server the client
  /// runs with, and a different one marks the client outdated. Only for a
  /// client that checks its server's build ([serverBuildFetcherProvider]).
  void _observe(String build) {
    if (state || ref.read(serverBuildFetcherProvider) == null) return;
    final polled = _polled;
    if (polled == null) {
      _polled = build;
    } else if (build != polled) {
      state = true;
    }
  }
}

/// Calls [_onResume] when the app returns to the foreground from any other
/// state (inactive, hidden, paused).
class _ResumeObserver with WidgetsBindingObserver {
  _ResumeObserver(this._last, this._onResume);

  AppLifecycleState? _last;
  final void Function() _onResume;

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final back =
        state == AppLifecycleState.resumed &&
        _last != null &&
        _last != AppLifecycleState.resumed;
    _last = state;
    if (back) _onResume();
  }
}
