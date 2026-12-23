import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'artifact_store.dart';

/// The web client's store: IndexedDB of the page's origin (localStorage holds 5
/// MB at most, and the model alone is 2–3 MB). If the browser refuses it
/// (private browsing in some browsers), blocks it (another tab holds an older
/// version) or does not answer within [_openWithin], the artifacts are kept in
/// memory: the client waits for this before its first screen, and a store that
/// never opens must not keep it blank.
Future<ArtifactStore> openArtifactStore() async {
  try {
    return IndexedDbArtifactStore(await _open().timeout(_openWithin));
  } on Object {
    return MemoryArtifactStore();
  }
}

/// How long the start waits for IndexedDB to open.
const _openWithin = Duration(seconds: 2);

const _dbName = 'oblik';
const _storeName = 'artifacts';
const _metaHashKey = '#metaHash';

Future<web.IDBDatabase> _open() {
  final done = Completer<web.IDBDatabase>();
  final request = web.window.indexedDB.open(_dbName, 1);
  request.onupgradeneeded = ((web.Event _) {
    final db = request.result! as web.IDBDatabase;
    if (!db.objectStoreNames.contains(_storeName)) {
      db.createObjectStore(_storeName);
    }
  }).toJS;
  request.onsuccess = ((web.Event _) {
    if (!done.isCompleted) done.complete(request.result! as web.IDBDatabase);
  }).toJS;
  request.onerror = ((web.Event _) {
    if (!done.isCompleted) done.completeError(StateError('IndexedDB'));
  }).toJS;
  request.onblocked = ((web.Event _) {
    if (!done.isCompleted) done.completeError(StateError('IndexedDB blocked'));
  }).toJS;
  return done.future;
}

/// The result of [request].
Future<JSAny?> _result(web.IDBRequest request) {
  final done = Completer<JSAny?>();
  request.onsuccess = ((web.Event _) {
    if (!done.isCompleted) done.complete(request.result);
  }).toJS;
  request.onerror = ((web.Event _) {
    if (!done.isCompleted) done.completeError(StateError('IndexedDB'));
  }).toJS;
  return done.future;
}

/// The artifacts in the object store `artifacts` of the database `oblik`: each
/// under its key as the JSON text of `{etag, json}`, and the `metaHash` under
/// `#metaHash`. A value that cannot be read counts as missing.
class IndexedDbArtifactStore implements ArtifactStore {
  IndexedDbArtifactStore(this._db);

  final web.IDBDatabase _db;

  web.IDBObjectStore _store(String mode) =>
      _db.transaction(_storeName.toJS, mode).objectStore(_storeName);

  Future<String?> _get(String key) async {
    try {
      final v = await _result(_store('readonly').get(key.toJS));
      return v.isA<JSString>() ? (v! as JSString).toDart : null;
    } on Object {
      return null;
    }
  }

  Future<void> _put(String key, String value) async {
    try {
      await _result(_store('readwrite').put(value.toJS, key.toJS));
    } on Object {
      // Full or refused: the next start reads it from the server.
    }
  }

  @override
  Future<String?> metaHash() async {
    final hash = await _get(_metaHashKey);
    return hash == null || hash.isEmpty ? null : hash;
  }

  @override
  Future<StoredArtifact?> read(String name, String paramsKey) async {
    final text = await _get(artifactKey(name, paramsKey));
    if (text == null) return null;
    try {
      final m = jsonDecode(text);
      if (m is Map && m['etag'] is String) {
        return StoredArtifact(etag: m['etag'] as String, json: m['json']);
      }
    } on Object {
      // damaged: none
    }
    return null;
  }

  @override
  Future<void> write(
    String name,
    String paramsKey, {
    required String etag,
    required Object? json,
    String? metaHash,
  }) async {
    await _put(
      artifactKey(name, paramsKey),
      jsonEncode({'etag': etag, 'json': json}),
    );
    await _put(_metaHashKey, metaHash ?? '');
  }

  @override
  Future<void> clear() async {
    try {
      await _result(_store('readwrite').clear());
    } on Object {
      // refused: nothing to forget
    }
  }
}
