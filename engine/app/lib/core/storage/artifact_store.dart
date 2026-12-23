/// The server artifacts the client keeps between sessions, so that the build
/// metadata (`meta.model`, 2–3 MB) is read once per build and rights, not on
/// every start of the program or reconnect to the server. Each artifact is kept
/// with its `etag`, and the store as a whole with the `metaHash` it was read
/// under (`changes.since`): with the same `metaHash` there is no call; with
/// another one the client calls with `ifNoneMatch`, and the server answers
/// `notModified` if the artifact is unchanged.
///
/// The web client keeps them in IndexedDB (localStorage holds 5 MB at most),
/// Linux and Windows in a file in the program's data folder, tests in memory. A
/// store that cannot be read counts as empty: the server sends everything
/// again.
library;

export 'artifact_store_io.dart'
    if (dart.library.js_interop) 'artifact_store_web.dart';

/// An artifact as the server gave it: its `etag` and its JSON.
final class StoredArtifact {
  const StoredArtifact({required this.etag, required this.json});

  final String etag;

  /// The decoded value of the answer (the `value` of `{etag, value}`).
  final Object? json;
}

/// The store of server artifacts.
abstract interface class ArtifactStore {
  /// The `metaHash` the kept artifacts were read under; `null` if nothing is
  /// kept yet.
  Future<String?> metaHash();

  /// The artifact [name] (`meta.model`) for the params [paramsKey] (`''` means
  /// no params); `null` if it is not kept.
  Future<StoredArtifact?> read(String name, String paramsKey);

  /// Stores the artifact [name] of [paramsKey] with its [etag] and [json] and
  /// marks the store as read under [metaHash]. With `null` (no known hash), the
  /// store does not match any `metaHash` until something is read under a known
  /// one.
  Future<void> write(
    String name,
    String paramsKey, {
    required String etag,
    required Object? json,
    String? metaHash,
  });

  /// Forgets everything.
  Future<void> clear();
}

/// The key of an artifact in a store.
String artifactKey(String name, String paramsKey) =>
    paramsKey.isEmpty ? name : '$name $paramsKey';

/// A store in memory: the default of the provider and of the tests, and
/// what a client without a place to keep the artifacts runs on.
class MemoryArtifactStore implements ArtifactStore {
  MemoryArtifactStore();

  String? _metaHash;
  final _items = <String, StoredArtifact>{};

  /// How many times the store was written (for tests).
  int writes = 0;

  @override
  Future<String?> metaHash() async => _metaHash;

  @override
  Future<StoredArtifact?> read(String name, String paramsKey) async =>
      _items[artifactKey(name, paramsKey)];

  @override
  Future<void> write(
    String name,
    String paramsKey, {
    required String etag,
    required Object? json,
    String? metaHash,
  }) async {
    writes++;
    _items[artifactKey(name, paramsKey)] = StoredArtifact(
      etag: etag,
      json: json,
    );
    _metaHash = metaHash;
  }

  @override
  Future<void> clear() async {
    _items.clear();
    _metaHash = null;
  }
}
