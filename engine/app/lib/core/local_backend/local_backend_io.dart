import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'local_backend.dart';

/// How long to wait for the first address line from `ledgerd` (the first start
/// creates the data directory and opens the database). On a Mac the system also
/// checks the whole file of a program just downloaded before its first start.
final _startTimeout = Duration(seconds: Platform.isMacOS ? 60 : 20);

/// How many last lines of `ledgerd` output are kept for the error screen.
const _keepLines = 12;

/// The server process this window started. Its stdin stays open as long as the
/// client runs; the list keeps the process (and the pipe) referenced.
final _owned = <Process>[];

/// Starts `ledgerd app` next to the client executable and waits for its address
/// (see `local_backend.dart`). [dataDir] is the data folder of a portable copy
/// (`core/portable`).
Future<LocalBackendStart> startLocalBackend({String? dataDir}) async {
  final candidates = ledgerdCandidates(
    Platform.resolvedExecutable,
    windows: Platform.isWindows,
    macos: Platform.isMacOS,
  );
  String? ledgerd;
  for (final c in candidates) {
    if (File(c).existsSync()) {
      ledgerd = c;
      break;
    }
  }
  if (ledgerd == null) {
    return LocalBackendFailed(
      'Поруч із програмою не знайдено сервер обліку '
      '(${Platform.isWindows ? 'ledgerd.exe' : 'ledgerd'}). '
      'Розпакуйте архів повністю й запускайте програму з розпакованої теки.',
      output: [for (final c in candidates) 'шукали: ${_tilde(c)}'],
    );
  }
  final Process process;
  try {
    process = await Process.start(
      ledgerd,
      ledgerdArguments(dataDir: dataDir),
      workingDirectory: File(ledgerd).parent.path,
    );
  } on ProcessException catch (e) {
    return LocalBackendFailed(
      'Сервер обліку не запустився: ${e.message}',
      output: ['файл: ${_tilde(ledgerd)}'],
    );
  }
  final lines = <String>[];
  final result = Completer<LocalBackendStart>();
  void keep(String line) {
    if (line.trim().isEmpty) return;
    lines.add(line);
    if (lines.length > _keepLines) lines.removeAt(0);
  }

  // Both streams are read to the end: a full pipe would block the server.
  process.stdout.transform(utf8.decoder).transform(const LineSplitter()).listen(
    (line) {
      keep(line);
      final event = parseLocalBackendEvent(line);
      if (event != null && !result.isCompleted) result.complete(event);
    },
  );
  process.stderr
      .transform(utf8.decoder)
      .transform(const LineSplitter())
      .listen(keep);
  unawaited(
    process.exitCode.then((code) {
      if (!result.isCompleted) {
        result.complete(
          LocalBackendFailed(
            'Сервер обліку завершився під час запуску (код $code).',
            output: List.of(lines),
          ),
        );
      }
    }),
  );
  final started = await result.future.timeout(
    _startTimeout,
    onTimeout: () => LocalBackendFailed(
      'Сервер обліку не відповів за ${_startTimeout.inSeconds} с.',
      output: List.of(lines),
    ),
  );
  switch (started) {
    case LocalBackendRunning(owned: true):
      _owned.add(process);
    case LocalBackendRunning(owned: false):
      // The other instance serves; this process exits by itself.
      break;
    case LocalBackendFailed():
      process.kill();
  }
  return started;
}

/// Closes the desktop window (after «Завершити роботу» stopped the server).
void closeDesktopWindow() => exit(0);

/// [path] with the home directory replaced by `~`: the error screen may end
/// up in a bug report screenshot.
String _tilde(String path) {
  final home =
      Platform.environment['HOME'] ?? Platform.environment['USERPROFILE'];
  if (home == null || home.isEmpty || !path.startsWith(home)) return path;
  return '~${path.substring(home.length)}';
}
