/// The local `ledgerd` of the desktop client: the «one click» mode.
///
/// A desktop build (`--dart-define=OBLIK_DESKTOP=true`) with no remote server
/// saved in the settings starts `ledgerd app --no-browser --exit-with-stdin`
/// from its own folder (or the parent folder) and reads one JSON line of its
/// stdout. `{"event":"listening","url":…,"localToken":…}` means this window
/// started the server; `{"event":"alreadyRunning","url":…,"localToken":…}`
/// means a server of this data directory was already running (another window,
/// the browser mode, an agent) and the window only connects to it. `localToken`
/// is the access token of the local clients (`core/rpc/local_token.dart`): with
/// it, the server treats the window as «this computer». The window holds the
/// stdin of the server it started, so when the client process ends, the OS
/// closes the pipe and the server stops gracefully by itself.
library;

import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../rpc/local_token.dart';

import 'local_backend_io.dart'
    if (dart.library.js_interop) 'local_backend_web.dart';

export 'local_backend_io.dart'
    if (dart.library.js_interop) 'local_backend_web.dart';

/// How starting the local server ended.
sealed class LocalBackendStart {
  const LocalBackendStart();
}

/// The local server is running at [url]. [owned] means this window started it
/// (and stops it by exiting); [localToken] is the access token of its local
/// clients (`null` for an older `ledgerd` that has none).
final class LocalBackendRunning extends LocalBackendStart {
  const LocalBackendRunning(this.url, {required this.owned, this.localToken});

  final Uri url;
  final bool owned;
  final String? localToken;
}

/// The local server did not start. [reason] is for the accountant; [output]
/// holds the last lines `ledgerd` printed (may be empty).
final class LocalBackendFailed extends LocalBackendStart {
  const LocalBackendFailed(this.reason, {this.output = const []});

  final String reason;
  final List<String> output;
}

/// The address event of a stdout line of `ledgerd app`, or `null` for any
/// other line (the banner, log lines).
LocalBackendRunning? parseLocalBackendEvent(String line) {
  final text = line.trim();
  if (!text.startsWith('{')) return null;
  final Object? json;
  try {
    json = jsonDecode(text);
  } on FormatException {
    return null;
  }
  if (json is! Map) return null;
  final url = json['url'];
  if (url is! String) return null;
  final uri = Uri.tryParse(url);
  if (uri == null || !uri.hasScheme || uri.host.isEmpty) return null;
  final base = uri.replace(path: '');
  final token = json['localToken'];
  final localToken = validLocalToken(token is String ? token : null);
  return switch (json['event']) {
    'listening' => LocalBackendRunning(
      base,
      owned: true,
      localToken: localToken,
    ),
    'alreadyRunning' => LocalBackendRunning(
      base,
      owned: false,
      localToken: localToken,
    ),
    _ => null,
  };
}

/// Arguments of the `ledgerd` the window starts. [dataDir] is the data folder
/// of a portable copy (`core/portable`): the window and its server use the same
/// folder wherever `ledgerd` is.
List<String> ledgerdArguments({String? dataDir}) => [
  'app',
  '--no-browser',
  '--exit-with-stdin',
  if (dataDir != null) ...['--data-dir', dataDir],
];

/// Where `ledgerd` is looked for, in order: the folder of the client's
/// executable [executable], then its parent folder; on macOS also
/// `Contents/Resources` of the app bundle. [windows] picks the file name and
/// the path separator.
List<String> ledgerdCandidates(
  String executable, {
  required bool windows,
  bool macos = false,
}) {
  final separator = windows ? r'\' : '/';
  final name = windows ? 'ledgerd.exe' : 'ledgerd';
  String parentOf(String path) {
    final i = path.lastIndexOf(separator);
    return i <= 0 ? path : path.substring(0, i);
  }

  final dir = parentOf(executable);
  final parent = parentOf(dir);
  return [
    '$dir$separator$name',
    if (macos) '$parent${separator}Resources$separator$name',
    if (parent != dir) '$parent$separator$name',
  ];
}

/// The local server of this window: `null` in the browser and in tests,
/// otherwise set by `main()` of a desktop build.
final localBackendProvider = Provider<LocalBackendController?>((ref) => null);

/// Starts the local server once and remembers the result; a failed start
/// can be retried.
class LocalBackendController {
  LocalBackendController({Future<LocalBackendStart> Function()? starter})
    : _starter = starter ?? startLocalBackend;

  /// The server of a portable copy with the data folder [dataDir].
  LocalBackendController.portable(String dataDir)
    : _starter = (() => startLocalBackend(dataDir: dataDir));

  final Future<LocalBackendStart> Function() _starter;
  Future<LocalBackendStart>? _pending;
  LocalBackendRunning? _running;

  /// The server this window talks to locally, once started.
  LocalBackendRunning? get running => _running;

  /// Starts `ledgerd` unless it already runs for this window.
  Future<LocalBackendStart> ensureStarted() {
    final running = _running;
    if (running != null) return Future.value(running);
    return _pending ??= _starter().then((result) {
      _pending = null;
      if (result is LocalBackendRunning) _running = result;
      return result;
    });
  }
}
