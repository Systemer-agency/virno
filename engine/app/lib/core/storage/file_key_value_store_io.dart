import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'key_value_store.dart';

/// The window settings in one JSON file `{key: value}`. The portable mode
/// (`core/portable`) keeps them in its data folder instead of
/// `shared_preferences` (`%APPDATA%` on Windows, `~/.local/share` on Linux).
/// The file is read once at [open]; every change replaces it through a
/// temporary one, so an interrupted write leaves the previous file. A file that
/// cannot be read or parsed counts as an empty store: the settings are the
/// defaults.
class FileKeyValueStore implements KeyValueStore {
  FileKeyValueStore._(this.file, this._values);

  /// Opens the store of [file] and reads its contents.
  static Future<FileKeyValueStore> open(File file) async =>
      FileKeyValueStore._(file, await _read(file));

  final File file;
  final Map<String, String> _values;

  /// The writes, one after another.
  Future<void> _writing = Future.value();

  static Future<Map<String, String>> _read(File file) async {
    try {
      if (!await file.exists()) return {};
      final decoded = jsonDecode(await file.readAsString());
      if (decoded is! Map) return {};
      return {
        for (final MapEntry(:key, :value) in decoded.entries)
          if (key is String && value is String) key: value,
      };
    } on Object {
      // A damaged file is an empty store: the settings are the defaults.
      return {};
    }
  }

  @override
  String? getString(String key) => _values[key];

  @override
  Future<void> setString(String key, String value) {
    _values[key] = value;
    return _save();
  }

  @override
  Future<void> remove(String key) {
    _values.remove(key);
    return _save();
  }

  Future<void> _save() {
    final text = const JsonEncoder.withIndent('  ').convert(_values);
    return _writing = _writing.then((_) async {
      try {
        await file.parent.create(recursive: true);
        final temp = File('${file.path}.tmp');
        await temp.writeAsString('$text\n', flush: true);
        await temp.rename(file.path);
      } on Object {
        // No space or no permission (a write-protected flash drive): the
        // settings stay in memory for this session.
      }
    });
  }
}
