import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import 'fake_rpc.dart';

/// The server side of `changes.since` and `presence.set` over [FakeRpc]: the
/// change feed of the database, its generation, the server build and who has
/// what open. The client learns what a test changes here on its next poll;
/// [onChange] (set by `pumpApp`) makes the poller ask immediately, so a test
/// does not need to wait 3 seconds.
class FakeChangeFeed {
  /// `version build` the server answers with.
  String build = '0.13.0 test-build';

  /// The `metaHash` the server returns (the build and the session rights);
  /// `null` means a server without it.
  String? metaHash;

  /// The database generation (a reset or restore creates a new one).
  String generation = 'gen-1';

  /// Makes every `changes.since` fail with this error (`null`: respond
  /// normally).
  RpcException? failure;

  /// Asks the client to poll now.
  void Function()? onChange;

  int _seq = 100;
  final _feed = <(int, JsonMap)>[];
  bool _expired = false;
  int _generations = 1;

  /// Who has each object open: `{sessionId, userId, name, mode}`.
  final presence = <String, List<JsonMap>>{};

  /// Registers the methods on [rpc] unless the test has its own.
  void install(FakeRpc rpc) {
    if (rpc.handlerOf('changes.since') == null) {
      rpc.on('changes.since', since);
    }
    if (rpc.handlerOf('presence.set') == null) {
      rpc.on('presence.set', (_) => null);
    }
  }

  /// The answer of `changes.since`.
  JsonMap since(JsonMap params) {
    final f = failure;
    if (f != null) throw f;
    final cursor = params['cursor'] as int?;
    final gen = params['generation'] as String?;
    final reset =
        cursor != null && (_expired || (gen != null && gen != generation));
    _expired = false;
    final watch = [
      for (final o in params['watch'] as List? ?? const []) o as String,
    ];
    return {
      'build': build,
      'metaHash': ?metaHash,
      'generation': generation,
      'cursor': _seq,
      'reset': reset,
      'changes': [
        if (cursor != null && !reset)
          for (final (seq, change) in _feed)
            if (seq > cursor) change,
      ],
      'presence': [
        for (final o in watch)
          if (presence[o] case final users? when users.isNotEmpty)
            {'object': o, 'users': users},
      ],
    };
  }

  /// A database change: `{entity, id, action, by?}`.
  void push(JsonMap change) => pushAll([change]);

  void pushAll(List<JsonMap> changes) {
    for (final c in changes) {
      _feed.add((++_seq, c));
    }
    onChange?.call();
  }

  /// The database was reset or restored: a new generation.
  void newGeneration() {
    generation = 'gen-${++_generations}';
    onChange?.call();
  }

  /// The client's cursor is older than the cleanup of the feed.
  void expireCursor() {
    _expired = true;
    onChange?.call();
  }

  /// [users] have [object] open (`[]`: nobody).
  void setPresence(String object, List<JsonMap> users) {
    presence[object] = users;
    onChange?.call();
  }

  /// Asks the client to poll now (after [failure] changes).
  void poll() => onChange?.call();

  /// The server now answers with a different `metaHash` (another build or other
  /// rights).
  void newMetaHash(String value) {
    metaHash = value;
    onChange?.call();
  }

  /// A different `ledgerd` build answers now.
  void newBuild(String value) {
    build = value;
    onChange?.call();
  }
}
