import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'artifact_store.dart';

/// The store of the desktop client: a file in the data folder of the
/// program ([artifactsFolder]); a system without one keeps them in memory.
Future<ArtifactStore> openArtifactStore() async {
  final folder = artifactsFolder(Platform.environment);
  if (folder == null) return MemoryArtifactStore();
  return FileArtifactStore(
    File('$folder${Platform.pathSeparator}artifacts.json'),
  );
}

/// The program's data folder, the one of `ledgerd` (`server::paths`):
/// `$XDG_DATA_HOME/chekchek` or `~/.local/share/chekchek` on Linux,
/// `%LOCALAPPDATA%\chekchek` on Windows,
/// `~/Library/Application Support/chekchek` on macOS; `null` if none is known.
String? artifactsFolder(Map<String, String> env, {String? os}) {
  final system = os ?? Platform.operatingSystem;
  String? nonEmpty(String? v) => v == null || v.isEmpty ? null : v;
  switch (system) {
    case 'windows':
      final appData = nonEmpty(env['LOCALAPPDATA']);
      return appData == null ? null : '$appData\\chekchek';
    case 'macos':
      final home = nonEmpty(env['HOME']);
      return home == null ? null : '$home/Library/Application Support/chekchek';
    case 'linux':
      final xdg = nonEmpty(env['XDG_DATA_HOME']);
      // A relative XDG_DATA_HOME is invalid by the XDG specification.
      if (xdg != null && xdg.startsWith('/')) return '$xdg/chekchek';
      final home = nonEmpty(env['HOME']);
      return home == null ? null : '$home/.local/share/chekchek';
    default:
      return null;
  }
}

/// The artifacts in one JSON file:
/// `{metaHash, artifacts: {key: {etag, json}}}`. It is read once, on first
/// access. Every write replaces the file through a temporary one, so an
/// interrupted write leaves the previous file. A file that cannot be read or
/// parsed counts as an empty store.
class FileArtifactStore implements ArtifactStore {
  FileArtifactStore(this.file);

  final File file;

  Future<_Content>? _content;

  /// The writes, one after another.
  Future<void> _writing = Future.value();

  Future<_Content> get _loaded => _content ??= _load();

  Future<_Content> _load() async {
    try {
      if (!await file.exists()) return _Content();
      final decoded = jsonDecode(await file.readAsString());
      if (decoded is! Map) return _Content();
      final items = <String, StoredArtifact>{};
      final artifacts = decoded['artifacts'];
      if (artifacts is Map) {
        for (final MapEntry(:key, :value) in artifacts.entries) {
          if (key is String && value is Map && value['etag'] is String) {
            items[key] = StoredArtifact(
              etag: value['etag'] as String,
              json: value['json'],
            );
          }
        }
      }
      final hash = decoded['metaHash'];
      return _Content(hash is String ? hash : null, items);
    } on Object {
      // A damaged file counts as an empty store: the server sends everything
      // again.
      return _Content();
    }
  }

  @override
  Future<String?> metaHash() async => (await _loaded).metaHash;

  @override
  Future<StoredArtifact?> read(String name, String paramsKey) async =>
      (await _loaded).items[artifactKey(name, paramsKey)];

  @override
  Future<void> write(
    String name,
    String paramsKey, {
    required String etag,
    required Object? json,
    String? metaHash,
  }) async {
    final content = await _loaded;
    content.items[artifactKey(name, paramsKey)] = StoredArtifact(
      etag: etag,
      json: json,
    );
    content.metaHash = metaHash;
    await _save(content);
  }

  @override
  Future<void> clear() async {
    final content = await _loaded;
    content.items.clear();
    content.metaHash = null;
    await _save(content);
  }

  Future<void> _save(_Content content) {
    final text = jsonEncode({
      'metaHash': content.metaHash,
      'artifacts': {
        for (final MapEntry(:key, :value) in content.items.entries)
          key: {'etag': value.etag, 'json': value.json},
      },
    });
    return _writing = _writing.then((_) async {
      try {
        await file.parent.create(recursive: true);
        final temp = File('${file.path}.tmp');
        await temp.writeAsString(text, flush: true);
        await temp.rename(file.path);
      } on Object {
        // No space or no permission: the artifacts stay in memory for this
        // session, and the next start reads them from the server.
      }
    });
  }
}

class _Content {
  _Content([this.metaHash, Map<String, StoredArtifact>? items])
    : items = items ?? {};

  String? metaHash;
  final Map<String, StoredArtifact> items;
}
