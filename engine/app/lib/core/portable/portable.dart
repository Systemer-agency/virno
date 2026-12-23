/// The portable mode of the desktop window (`engine/docs/help/19-admin.md`
/// «Портативний режим»): with a [portableConfigFile] file next to the
/// executable, the program keeps everything (the `ledgerd` databases, the
/// window settings, the server artifacts) in a folder beside it,
/// [portableDefaultDataDir] by default, and nothing in the OS user's folders
/// (`%APPDATA%` on Windows, `~/.local/share` on Linux).
///
/// `ledgerd` reads the same file the same way (`server::portable`). The window
/// also passes the folder to the `ledgerd` it starts (`--data-dir`), so both
/// use one folder wherever `ledgerd` lies. A file that cannot be read stops the
/// start with a message: the mode exists to prevent a portable copy from
/// quietly writing elsewhere.
library;

import 'dart:convert';

export 'portable_io.dart' if (dart.library.js_interop) 'portable_web.dart';

/// The file that switches the portable mode on, next to the executable.
const portableConfigFile = 'chekchek.portable.json';

/// The data folder of the portable mode when the file names none, relative to
/// the executable's folder. `data/` there belongs to the program itself
/// (Flutter's files, the demo images) and is replaced by a new version.
const portableDefaultDataDir = 'chekchek-data';

/// The content of a [portableConfigFile] with the default folder, for the
/// messages.
const _example = '{"dataDir": "$portableDefaultDataDir"}';

/// What the executable's folder says about the portable mode.
sealed class PortableLookup {
  const PortableLookup();
}

/// No [portableConfigFile]: the program uses the OS user's folders as usual.
final class NotPortable extends PortableLookup {
  const NotPortable();
}

/// A portable copy: everything in [dataDir].
final class Portable extends PortableLookup {
  const Portable({
    required this.config,
    required this.dataDir,
    required this.windows,
  });

  /// The file that switched the mode on.
  final String config;

  /// The data folder of `ledgerd` (its `--data-dir`).
  final String dataDir;

  /// The paths are of Windows (`\`).
  final bool windows;

  /// A window file in `client/` inside [dataDir].
  String clientFile(String name) {
    final sep = windows ? r'\' : '/';
    return '$dataDir${sep}client$sep$name';
  }
}

/// [portableConfigFile] exists but cannot be used; [reason] tells the user why
/// and what to do.
final class PortableBroken extends PortableLookup {
  const PortableBroken(this.reason);

  final String reason;
}

/// The folder of the file at [path]; [windows] selects Windows separators.
String parentFolder(String path, {required bool windows}) {
  final i = windows
      ? path.lastIndexOf(RegExp(r'[\\/]'))
      : path.lastIndexOf('/');
  return i <= 0 ? path : path.substring(0, i);
}

/// The portable mode for the executable's folder [folder], whose
/// [portableConfigFile] holds [bytes] (`null` if there is no such file);
/// [windows] means the paths are Windows paths. The rules are those of
/// `server::portable`.
PortableLookup portableIn(
  String folder,
  List<int>? bytes, {
  required bool windows,
}) {
  if (bytes == null) return const NotPortable();
  final sep = windows ? r'\' : '/';
  final config = '$folder$sep$portableConfigFile';
  PortableBroken broken(String why) => PortableBroken(
    'Файл портативного режиму $config не прочитано: $why. Виправте його '
    '(приклад вмісту: $_example) або видаліть, '
    'щоб програма зберігала дані в теці користувача',
  );
  final String text;
  try {
    text = utf8.decode(bytes);
  } on FormatException {
    return broken('файл не в кодуванні UTF-8 (збережіть його як UTF-8)');
  }
  // Windows Notepad may begin a UTF-8 file with a byte order mark.
  final body = text.startsWith('\uFEFF') ? text.substring(1) : text;
  var dataDir = portableDefaultDataDir;
  if (body.trim().isNotEmpty) {
    final Object? json;
    try {
      json = jsonDecode(body);
    } on FormatException catch (e) {
      return broken('це не JSON (${e.message})');
    }
    if (json is! Map<String, Object?>) {
      return broken('це не JSON-об\'єкт');
    }
    for (final key in json.keys) {
      if (key != 'dataDir') {
        return broken('невідомий ключ «$key»');
      }
    }
    if (json.containsKey('dataDir')) {
      final value = json['dataDir'];
      if (value is! String) return broken('шлях до теки даних — не рядок');
      dataDir = value.trim();
    }
  }
  if (dataDir.isEmpty) return broken('шлях до теки даних порожній');
  return switch (_classify(dataDir, windows: windows)) {
    _Absolute() => Portable(config: config, dataDir: dataDir, windows: windows),
    _Relative() => Portable(
      config: config,
      dataDir: '$folder$sep$dataDir',
      windows: windows,
    ),
    _Ambiguous(:final why) => broken('шлях до теки даних «$dataDir»: $why'),
  };
}

sealed class _Kind {
  const _Kind();
}

final class _Absolute extends _Kind {
  const _Absolute();
}

final class _Relative extends _Kind {
  const _Relative();
}

final class _Ambiguous extends _Kind {
  const _Ambiguous(this.why);
  final String why;
}

_Kind _classify(String text, {required bool windows}) {
  if (text.startsWith('~')) {
    return const _Ambiguous(
      '«~» не розкривається в домашню теку: вкажіть повний шлях',
    );
  }
  if (!windows) {
    return text.startsWith('/') ? const _Absolute() : const _Relative();
  }
  bool sep(int i) => i < text.length && (text[i] == r'\' || text[i] == '/');
  final drive = RegExp(r'^[A-Za-z]:').hasMatch(text);
  if (drive && sep(2)) return const _Absolute();
  // \\server\share, \\?\C:\…
  if (sep(0) && sep(1)) return const _Absolute();
  if (sep(0)) {
    return const _Ambiguous(
      r'шлях від кореня поточного диска: вкажіть диск (D:\…) або шлях '
      'відносно теки програми',
    );
  }
  if (drive) {
    return const _Ambiguous(
      r'шлях відносно поточної теки диска: вкажіть повний шлях (D:\…) або '
      'шлях відносно теки програми',
    );
  }
  return const _Relative();
}
