import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:http/http.dart' as http;

import '../diagnostics/client_diagnostics.dart';
import '../json.dart';
import '../models/api_docs.dart' show ApiEffect;
import '../wire_enum.dart';
import '../validation/validation_errors.dart';
import 'page_exit.dart';
import 'local_token.dart';
import 'rpc_exception.dart';

export 'rpc_exception.dart';

/// One call inside a batch.
class RpcRequest {
  const RpcRequest(this.method, [this.params]);

  final String method;
  final JsonMap? params;
}

/// Result of one call inside a batch: either [value] or [error].
class RpcOutcome {
  const RpcOutcome.success(this.value) : error = null;
  const RpcOutcome.failure(RpcException this.error) : value = null;

  final Object? value;
  final RpcException? error;

  bool get isError => error != null;

  /// Returns the value or throws the call's [RpcException].
  Object? get valueOrThrow {
    final e = error;
    if (e != null) throw e;
    return value;
  }
}

/// The server answered a call with a 1007 that ends its session
/// ([RpcException.isSessionLost]: no session, the session ended, the user is
/// disabled or unknown). The client returns to the login screen if the call was
/// sent with the token of the session the client is in ([token]). A call sent
/// without a token, or with the token of a session the client has left (another
/// database opened while the call was in flight), says nothing about the
/// client's session.
///
/// A rejection of one call (1007 `FORBIDDEN`, `WRONG_BASE`:
/// [RpcException.isForbidden]) is not reported: the session stays, and the
/// caller shows the rejection.
class AuthLost {
  const AuthLost(this.error, {this.token});

  final RpcException error;

  /// The session token the call was sent with; `null` if it was sent without
  /// one.
  final String? token;

  /// `error.data.kind`: an `AuthErrorKind` that ends the session, `null` from
  /// a server before the kinds.
  String? get kind => error.kind;
}

/// A transport that reports [AuthLost] (the HTTP client and the test fake).
abstract interface class AuthTransport {
  Stream<AuthLost> get authLost;
}

/// One state of a call that the client retries by itself; the status line shows
/// «повторюю …» from these (`st-poll`).
///
/// A call goes through `attempt` 1…[maxRetries] (each state comes before its
/// [wait]) and ends with one [done] state, with a result or the last error.
class RpcRetryState {
  const RpcRetryState.waiting({
    required this.requestId,
    required this.method,
    required this.attempt,
    required this.wait,
    required RpcException this.cause,
  }) : done = false,
       failed = false;

  const RpcRetryState.done({
    required this.requestId,
    required this.method,
    required this.attempt,
    required this.failed,
  }) : done = true,
       wait = Duration.zero,
       cause = null;

  /// The most repeats of one call.
  static const maxRetries = 3;

  /// The `requestId` of the call (of the first item of a batch): the states
  /// of one call share it.
  final String requestId;

  /// The method (the methods of a batch joined by «, »).
  final String method;

  /// The number of the retry about to be sent; in [done], the number of retries
  /// sent.
  final int attempt;

  /// How long the client waits before the repeat.
  final Duration wait;

  /// Why the call is repeated (1009, no connection, no answer in time).
  final RpcException? cause;

  /// The call ended: no more states of it follow.
  final bool done;

  /// [done] with an error (the repeats did not help).
  final bool failed;

  /// Whether the cause was a busy or upgrading database (1009), not the
  /// connection.
  bool get busy => cause?.isBusy ?? false;

  /// The database is being upgraded after a program update (1009 `UPGRADING`):
  /// «База оновлюється після оновлення програми…».
  bool get upgrading => cause?.isUpgrading ?? false;

  @override
  String toString() => done
      ? 'RpcRetryState.done($method, $attempt, failed: $failed)'
      : 'RpcRetryState.waiting($method, $attempt, $wait, ${cause?.code})';
}

/// A transport that repeats calls by itself and reports it (the HTTP client).
abstract interface class RetryTransport {
  Stream<RpcRetryState> get retries;
}

/// A transport that can send a call while the page goes away
/// (`page_exit.dart`): the browser finishes it after the page is gone. There is
/// no answer and no retry; it is a window's last word (`presence.set {}`).
abstract interface class ExitTransport {
  void callOnExit(String method, JsonMap params);
}

/// How the client may repeat a call that failed in transit.
enum RpcRepeat {
  /// An engine call or a server-level read: retried after no connection, no
  /// answer in time or 1009. The engine answers a retry of a write with the
  /// same `requestId` from its stored result (`sys_core_api_requests`) instead
  /// of running it again.
  always,

  /// A server-level method that changes something (`infobase.create`,
  /// `bug.report` …): it does not know about `requestId`, so only 1009 (the
  /// call did not start) is retried; a lost answer is
  /// [RpcErrorCode.unconfirmed].
  onlyBusy,
}

/// Which methods are server-level writes, taken from the server's OpenRPC
/// document rather than a list in the client.
///
/// The server answers its own methods (`x-module: server`) and passes every
/// other name to the engine (`server/src/rpc.rs`), so the server-level methods
/// alone decide: any method outside them is the engine's. The client reads them
/// from `api.module {code: "server"}`, which has the same `x-module` /
/// `x-effect` as `rpc.discover` in 6 KB instead of 3 MB: `methods[]` with
/// `effect`, and `clientMethods` (the service methods of the interface) without
/// it, which count as writes.
class RpcMethodKinds {
  const RpcMethodKinds({
    this.serverReads = const {},
    this.serverWrites = const {},
  });

  /// From the result of `api.module {code: "server"}`; [FormatException] for
  /// another shape.
  factory RpcMethodKinds.fromServerModule(Object? result) {
    final r = JsonReader(asJsonMap(result, 'api.module'));
    if (r.map['methods'] is! List) {
      throw const FormatException('api.module server: немає methods');
    }
    final reads = <String>{};
    final writes = <String>{};
    for (final m in r.mapList('methods')) {
      final name = JsonReader(m).optString('name');
      if (name == null || name.isEmpty) continue;
      final effect = parseWire(
        ApiEffect.values,
        JsonReader(m).optString('effect'),
      );
      (effect == ApiEffect.none ? reads : writes).add(name);
    }
    writes.addAll(r.stringList('clientMethods').where((n) => n.isNotEmpty));
    return RpcMethodKinds(serverReads: reads, serverWrites: writes);
  }

  /// Server-level methods that change nothing (`x-effect: NONE`).
  final Set<String> serverReads;

  /// Server-level methods that change something.
  final Set<String> serverWrites;

  RpcRepeat of(String method) =>
      serverWrites.contains(method) ? RpcRepeat.onlyBusy : RpcRepeat.always;
}

/// JSON-RPC transport used by the whole app. Implemented by [HttpRpcClient]
/// in production and by `FakeRpc` in tests.
abstract interface class Rpc {
  /// Calls [method] and returns its `result`, or throws [RpcException].
  Future<Object?> call(String method, [JsonMap? params]);

  /// Sends all [requests] in a single HTTP request. Outcomes are returned in
  /// the order of [requests]; a failing call does not fail the others.
  /// Transport failures throw [RpcException].
  Future<List<RpcOutcome>> batch(List<RpcRequest> requests);
}

/// `POST /rpc` client (JSON-RPC 2.0, with batch support).
///
/// Every request carries `Authorization: Bearer <token>` when [tokenOf] gives a
/// session token, and `X-Oblik-Local-Token` when the client has the access
/// token of the local clients of `ledgerd app` ([localToken],
/// `local_token.dart`). A 1007 answer that ends the session is reported on
/// [authLost] ([AuthLost]).
///
/// Each call is recorded in the ring buffer of [diagnostics] (method,
/// parameters, duration, error) for bug reports.
///
/// Every call carries `requestId` (a UUID) in its params: each item of a batch
/// has its own, and a retry keeps the same one. A call that failed in transit
/// is retried up to [RpcRetryState.maxRetries] times after [retryDelays]
/// ([RpcRepeat]), and the retries are reported on [retries]. 1001 and the other
/// answers of the server are never retried.
///
/// A call made without user input ([backgroundOf], `UserInputClock`) carries
/// `background: true` (each item of a batch and each retry too), so the server
/// does not count it as session activity.
class HttpRpcClient
    implements Rpc, AuthTransport, RetryTransport, ExitTransport {
  HttpRpcClient({
    required this.endpoint,
    http.Client? client,
    this.timeout = const Duration(seconds: 60),
    this._tokenOf,
    this.localToken,
    this.diagnostics,
    this.backgroundOf,
    this.retryDelays = defaultRetryDelays,
    RpcMethodKinds? methodKinds,
    Future<void> Function(Duration)? sleep,
  }) : _client = client ?? http.Client(),
       _kinds = methodKinds,
       _sleep = sleep ?? Future<void>.delayed;

  final Uri endpoint;
  final Duration timeout;

  /// The access token of the local clients, sent with every request (`null` if
  /// there is none: a remote server, development).
  final String? localToken;

  /// Methods where a single call may legitimately run longer than [timeout]. A
  /// step of filling a full-volume demo database posts a whole day of
  /// documents, which takes tens of seconds on a slow machine; the server
  /// bounds the step itself. Closing one month of a full database, and the dry
  /// run of its re-closing, took 6–120 s on a loaded development machine, and
  /// longer on a Raspberry Pi. A closing is atomic, so the client waits for it
  /// instead of declaring it lost after a minute.
  static const longCalls = {
    'infobase.demo.extend': Duration(minutes: 5),
    // A step of a closing plan: one month closing.
    'closing.plan.step': Duration(minutes: 5),
    // Long server operations run in their own steps; the call waits for them to
    // end, up to the server's limit (30 min), and then gets the state of the
    // task.
    'closing.year.close': Duration(minutes: 31),
    'doc.repost': Duration(minutes: 31),
    'closing.afterUpdate.step': Duration(minutes: 5),
    // An option that changes the cost from 1 January recalculates the whole
    // year in this one call, which takes minutes on a full database. A client
    // that gave up after a minute would report that nothing was saved although
    // it was.
    'policy.set': Duration(minutes: 31),
  };
  final ClientDiagnostics? diagnostics;

  /// Whether a call made now is made without user input (`null` means never);
  /// such a call carries `background: true`.
  final bool Function()? backgroundOf;
  final http.Client _client;
  final String? Function()? _tokenOf;
  final _authLost = StreamController<AuthLost>.broadcast();
  final _retries = StreamController<RpcRetryState>.broadcast();
  int _nextId = 1;

  /// The waits before the 1st, 2nd and 3rd repeat.
  static const defaultRetryDelays = [
    Duration(milliseconds: 500),
    Duration(seconds: 1),
    Duration(seconds: 2),
  ];

  /// The longest wait the server may ask for with `retryAfterMs` of 1009.
  static const maxRetryAfter = Duration(seconds: 10);

  /// How many times a call is retried while its database is being upgraded
  /// (1009 `UPGRADING`; the server asks for 3 s between retries: ≈ 10 minutes).
  /// After a program update the server upgrades the databases in the background
  /// (`server::upgrade`), which takes minutes for a full database on a
  /// Raspberry Pi. Meanwhile the user sees «База оновлюється після оновлення
  /// програми…».
  static const upgradingRepeats = 200;

  /// How long the client waits for the kinds of the methods.
  static const kindsTimeout = Duration(seconds: 10);

  /// The message of a server-level write whose answer was lost.
  static const unconfirmedMessage =
      'Не вдалося дочекатися відповіді сервера; перевірте результат';

  /// The waits before the repeats; their count is the most repeats.
  final List<Duration> retryDelays;
  final Future<void> Function(Duration) _sleep;

  /// The method kinds: passed in, or read from the server after the first
  /// answer. `null` until then, and a call lost in transit is not retried.
  RpcMethodKinds? _kinds;
  Future<RpcMethodKinds?>? _loadingKinds;

  /// The session token sent with the next request.
  String? get token => _tokenOf?.call();

  @override
  Stream<AuthLost> get authLost => _authLost.stream;

  @override
  Stream<RpcRetryState> get retries => _retries.stream;

  static const _baseHeaders = {
    'Content-Type': 'application/json; charset=utf-8',
  };

  Map<String, String> get _headers => _headersOf(token);

  Map<String, String> _headersOf(String? t) {
    final local = localToken;
    return {
      ..._baseHeaders,
      if (t != null && t.isNotEmpty) 'Authorization': 'Bearer $t',
      if (local != null && local.isNotEmpty) localTokenHeader: local,
    };
  }

  @override
  void callOnExit(String method, JsonMap params) => postOnExit(
    endpoint,
    _headers,
    jsonEncode(_envelope(_nextId++, method, params)),
  );

  /// [outcome] of a request that went with [token]; a 1007 that ends the
  /// session is reported on [authLost] with that token, a refusal of the call
  /// ([RpcException.isForbidden]) is not.
  RpcOutcome _report(RpcOutcome outcome, String? token) {
    final e = outcome.error;
    if (e != null && e.isSessionLost && !_authLost.isClosed) {
      _authLost.add(AuthLost(e, token: token));
    }
    return outcome;
  }

  JsonMap _envelope(int id, String method, JsonMap params) => {
    'jsonrpc': '2.0',
    'id': id,
    'method': method,
    'params': params,
  };

  /// [params] plus the dispatcher's params: `requestId` (the caller's own, or a
  /// new UUID) and `background: true` when [background] and the caller set
  /// none. The server takes both off before the method sees its params
  /// (`DispatchParams::take`, `take_background`).
  static JsonMap _dispatchParams(JsonMap? params, {required bool background}) {
    final own = params?['requestId'];
    final hasId = own is String && own.trim().isNotEmpty;
    final mark = background && !(params?.containsKey('background') ?? false);
    if (hasId && !mark) return params!;
    return {
      ...?params,
      if (!hasId) 'requestId': newRequestId(),
      if (mark) 'background': true,
    };
  }

  bool get _background => backgroundOf?.call() ?? false;

  @override
  Future<Object?> call(String method, [JsonMap? params]) async {
    final startedAt = DateTime.now();
    final session = diagnostics?.session;
    final watch = Stopwatch()..start();
    final sent = _dispatchParams(params, background: _background);
    // Running until answered: a bug report shows what still waits.
    final running = diagnostics?.callStarted(
      method: method,
      requestId: sent['requestId'] as String?,
      background: sent['background'] == true,
    );
    try {
      final value = await _call(method, sent);
      _log(method, params, sent, startedAt, watch.elapsed, session: session);
      return value;
    } on RpcException catch (e) {
      _log(
        method,
        params,
        sent,
        startedAt,
        watch.elapsed,
        error: e,
        session: session,
      );
      rethrow;
    } finally {
      if (running != null) diagnostics?.callEnded(running);
    }
  }

  /// Logs a call with its caller's params, plus the `requestId` and the
  /// `background` flag it was sent with ([sent]). [session] is the diagnostics
  /// session at the call's start (`ClientDiagnostics.recordCall`).
  void _log(
    String method,
    JsonMap? params,
    JsonMap sent,
    DateTime startedAt,
    Duration duration, {
    RpcException? error,
    bool batch = false,
    int? session,
  }) => diagnostics?.recordCall(
    method: method,
    params: params,
    requestId: sent['requestId'] as String?,
    background: sent['background'] == true,
    startedAt: startedAt,
    duration: duration,
    errorCode: error?.code,
    errorMessage: error?.message,
    errorKind: error?.kind,
    errorFields: error == null ? const [] : ValidationErrors.of(error).all,
    batch: batch,
    session: session,
  );

  /// One call with its [sent] params (`requestId` already in them).
  Future<Object?> _call(String method, JsonMap sent) async {
    final requestId = sent['requestId']! as String;
    final body = jsonEncode(_envelope(_nextId++, method, sent));
    final limit = longCalls[method] ?? timeout;
    var repeats = 0;
    while (true) {
      try {
        final (:decoded, :token) = await _post(body, limit);
        if (decoded is! Map) {
          throw const RpcException(
            code: RpcErrorCode.badResponse,
            message: 'Сервер повернув некоректну відповідь',
          );
        }
        final value = _report(_unwrap(asJsonMap(decoded)), token).valueOrThrow;
        _answered(requestId, method, repeats, failed: false);
        return value;
      } on RpcException catch (e) {
        final next = await _repeatAfter(e, [method], repeats);
        if (next == null) {
          _answered(requestId, method, repeats, failed: true);
          throw _final(e, [method]);
        }
        repeats++;
        await _wait(requestId, method, repeats, next, e);
      }
    }
  }

  /// The wait before retry number `repeats + 1` of a call of [methods] that
  /// failed with [e]; `null` if it is not retried.
  Future<Duration?> _repeatAfter(
    RpcException e,
    List<String> methods,
    int repeats,
  ) async {
    if (e.isUpgrading) {
      if (repeats >= upgradingRepeats) return null;
      final asked =
          e.retryAfter ?? retryDelays[repeats.clamp(0, retryDelays.length - 1)];
      return asked > maxRetryAfter ? maxRetryAfter : asked;
    }
    if (repeats >= retryDelays.length) return null;
    final delay = retryDelays[repeats];
    if (e.isBusy) {
      final asked = e.retryAfter;
      if (asked == null) return delay;
      return asked > maxRetryAfter ? maxRetryAfter : asked;
    }
    if (!e.isLostInTransit) return null;
    final kinds = await _ensureKinds();
    if (kinds == null) return null;
    final always = methods.every((m) => kinds.of(m) == RpcRepeat.always);
    return always ? delay : null;
  }

  /// The error a call ends with: a lost answer of a server-level write is
  /// [RpcErrorCode.unconfirmed].
  RpcException _final(RpcException e, List<String> methods) {
    final kinds = _kinds;
    if (!e.isLostInTransit || kinds == null) return e;
    final writes = [
      for (final m in methods)
        if (kinds.of(m) == RpcRepeat.onlyBusy) m,
    ];
    if (writes.isEmpty) return e;
    return RpcException(
      code: RpcErrorCode.unconfirmed,
      message: unconfirmedMessage,
      data: {'methods': writes, 'cause': e.message, 'causeCode': e.code},
    );
  }

  Future<void> _wait(
    String requestId,
    String method,
    int attempt,
    Duration wait,
    RpcException cause,
  ) async {
    if (!_retries.isClosed) {
      _retries.add(
        RpcRetryState.waiting(
          requestId: requestId,
          method: method,
          attempt: attempt,
          wait: wait,
          cause: cause,
        ),
      );
    }
    await _sleep(wait);
  }

  /// The call ended: the last state of a repeated call; the first answer of
  /// the server also starts reading the kinds of the methods.
  void _answered(
    String requestId,
    String method,
    int repeats, {
    required bool failed,
  }) {
    if (repeats > 0 && !_retries.isClosed) {
      _retries.add(
        RpcRetryState.done(
          requestId: requestId,
          method: method,
          attempt: repeats,
          failed: failed,
        ),
      );
    }
    if (!failed && _kinds == null && _loadingKinds == null) {
      unawaited(_ensureKinds());
    }
  }

  /// The method kinds, read once from `api.module {code: "server"}` (not logged
  /// in [diagnostics]); `null` if the server did not give them, and the next
  /// call asks again.
  Future<RpcMethodKinds?> _ensureKinds() {
    final known = _kinds;
    if (known != null) return Future.value(known);
    return _loadingKinds ??= () async {
      try {
        final limit = timeout < kindsTimeout ? timeout : kindsTimeout;
        final (:decoded, token: _) = await _post(
          jsonEncode(
            _envelope(_nextId++, 'api.module', {
              'code': 'server',
              'requestId': newRequestId(),
            }),
          ),
          limit,
        );
        final outcome = decoded is Map
            ? _unwrap(asJsonMap(decoded))
            : const RpcOutcome.failure(
                RpcException(code: RpcErrorCode.badResponse, message: ''),
              );
        if (outcome.isError) return null;
        return _kinds = RpcMethodKinds.fromServerModule(outcome.value);
      } on RpcException {
        return null;
      } on FormatException {
        return null;
      } finally {
        _loadingKinds = null;
      }
    }();
  }

  @override
  Future<List<RpcOutcome>> batch(List<RpcRequest> requests) async {
    if (requests.isEmpty) return const [];
    final startedAt = DateTime.now();
    final session = diagnostics?.session;
    final watch = Stopwatch()..start();
    final background = _background;
    final sent = [
      for (final r in requests)
        _dispatchParams(r.params, background: background),
    ];
    // Each item is running until the batch is answered.
    final running = [
      for (var i = 0; i < requests.length; i++)
        diagnostics?.callStarted(
          method: requests[i].method,
          requestId: sent[i]['requestId'] as String?,
          background: sent[i]['background'] == true,
        ),
    ];
    try {
      final outcomes = await _batch(requests, sent);
      for (var i = 0; i < requests.length; i++) {
        _log(
          requests[i].method,
          requests[i].params,
          sent[i],
          startedAt,
          watch.elapsed,
          error: outcomes[i].error,
          batch: true,
          session: session,
        );
      }
      return outcomes;
    } on RpcException catch (e) {
      for (var i = 0; i < requests.length; i++) {
        _log(
          requests[i].method,
          requests[i].params,
          sent[i],
          startedAt,
          watch.elapsed,
          error: e,
          batch: true,
          session: session,
        );
      }
      rethrow;
    } finally {
      for (final id in running) {
        if (id != null) diagnostics?.callEnded(id);
      }
    }
  }

  /// One HTTP request for all items. A lost answer retries the whole batch if
  /// every item may be retried; the items answered with 1009 are retried on
  /// their own, each with its own `requestId`.
  Future<List<RpcOutcome>> _batch(
    List<RpcRequest> requests,
    List<JsonMap> sent,
  ) async {
    final firstId = _nextId;
    _nextId += requests.length;
    final envelopes = [
      for (var i = 0; i < requests.length; i++)
        _envelope(firstId + i, requests[i].method, sent[i]),
    ];
    final requestId =
        asJsonMap(envelopes.first['params'])['requestId']! as String;
    final outcomes = List<RpcOutcome?>.filled(requests.length, null);
    var pending = [for (var i = 0; i < requests.length; i++) i];
    var repeats = 0;
    String label() => {for (final i in pending) requests[i].method}.join(', ');
    while (true) {
      final methods = [for (final i in pending) requests[i].method];
      List<RpcOutcome> answered;
      try {
        answered = await _batchOnce(
          [for (final i in pending) envelopes[i]],
          [for (final i in pending) firstId + i],
          methods,
        );
      } on RpcException catch (e) {
        final next = await _repeatAfter(e, methods, repeats);
        if (next == null) {
          _answered(requestId, label(), repeats, failed: true);
          throw _final(e, methods);
        }
        repeats++;
        await _wait(requestId, label(), repeats, next, e);
        continue;
      }
      final busy = <int>[];
      for (var k = 0; k < pending.length; k++) {
        outcomes[pending[k]] = answered[k];
        if (answered[k].error?.isBusy ?? false) busy.add(pending[k]);
      }
      final next = busy.isEmpty
          ? null
          : await _repeatAfter(outcomes[busy.first]!.error!, const [], repeats);
      if (next == null) {
        _answered(requestId, label(), repeats, failed: busy.isNotEmpty);
        return [for (final o in outcomes) o!];
      }
      pending = busy;
      repeats++;
      await _wait(
        requestId,
        label(),
        repeats,
        next,
        outcomes[busy.first]!.error!,
      );
    }
  }

  Future<List<RpcOutcome>> _batchOnce(
    List<JsonMap> body,
    List<int> ids,
    List<String> methods,
  ) async {
    final (:decoded, :token) = await _post(jsonEncode(body), timeout);
    if (decoded is Map) {
      // A single error object for the whole batch (e.g. parse error).
      final whole = _unwrap(asJsonMap(decoded));
      final e = whole.error;
      if (e != null && _withoutSession(e, token)) {
        throw await _lostSession(e, token!);
      }
      final outcome = _report(whole, token);
      if (outcome.isError) throw outcome.error!;
    }
    if (decoded is! List) {
      throw const RpcException(
        code: RpcErrorCode.badResponse,
        message: 'Сервер повернув некоректну відповідь на пакетний запит',
      );
    }
    final byId = <int, RpcOutcome>{};
    for (final item in decoded) {
      if (item is! Map) continue;
      final map = asJsonMap(item);
      final id = JsonReader(map).optInt('id');
      if (id != null) byId[id] = _report(_unwrap(map), token);
    }
    return [
      for (var i = 0; i < ids.length; i++)
        byId[ids[i]] ??
            RpcOutcome.failure(
              RpcException(
                code: RpcErrorCode.badResponse,
                message:
                    'Сервер не повернув відповідь на виклик «${methods[i]}»',
              ),
            ),
    ];
  }

  /// Whether [e] is −32600 `BATCH_TOO_LARGE_WITHOUT_SESSION` for a batch, or
  /// `BODY_TOO_LARGE_WITHOUT_SESSION` (HTTP 413) for a body, sent with a token.
  /// The server found no live session for it and did not read the request: the
  /// session ended (a password changed elsewhere, the administrator ended it,
  /// or it was idle), as a 1007 for one call would say (an import of a
  /// statement after the session ended is reported the same way).
  static bool _withoutSession(RpcException e, String? token) =>
      e.code == RpcErrorCode.invalidRequest &&
      (e.kind == 'BATCH_TOO_LARGE_WITHOUT_SESSION' ||
          e.kind == 'BODY_TOO_LARGE_WITHOUT_SESSION') &&
      token != null &&
      token.isNotEmpty;

  /// The 1007 of the session [token] whose batch was rejected as having no
  /// session ([_withoutSession]). One light call of a method that needs the
  /// session (`changes.since`, which the poll calls anyway, so it is not
  /// activity) gives the reason, and the loss is reported on [authLost] as for
  /// one call. Only the server's own word ends the session: the server also
  /// gives this rejection to a live session when its database fails for a
  /// moment. So a probe that does not answer (the network) or passes (the
  /// session is alive after all) leaves the batch rejection as it was, and the
  /// next poll reports a real end. If the client holds another token by now, it
  /// does not probe: the batch says nothing about that session.
  Future<RpcException> _lostSession(RpcException refusal, String token) async {
    if (this.token != token) return refusal;
    final RpcOutcome probe;
    try {
      final (:decoded, token: _) = await _post(
        jsonEncode(_envelope(_nextId++, 'changes.since', const {})),
        timeout,
      );
      if (decoded is! Map) return refusal;
      probe = _unwrap(asJsonMap(decoded));
    } on RpcException catch (e) {
      // A 1007 given by the HTTP status is the server's own word, reported by
      // `_post`.
      return e.isSessionLost ? e : refusal;
    }
    final lost = probe.error;
    if (lost == null || !lost.isSessionLost) return refusal;
    _report(probe, token);
    return lost;
  }

  RpcOutcome _unwrap(JsonMap response) {
    if (response.containsKey('error') && response['error'] != null) {
      return RpcOutcome.failure(RpcException.fromJson(response['error']));
    }
    if (!response.containsKey('result')) {
      return const RpcOutcome.failure(
        RpcException(
          code: RpcErrorCode.badResponse,
          message: 'Відповідь сервера не містить результату',
        ),
      );
    }
    return RpcOutcome.success(response['result']);
  }

  /// One HTTP request: returns the decoded answer and the session [token] the
  /// request was sent with. The token is read once, so the answer is reported
  /// with the token it was given for, regardless of what the client holds by
  /// the time it comes.
  Future<({Object? decoded, String? token})> _post(
    String body,
    Duration limit,
  ) async {
    final token = this.token;
    final http.Response response;
    try {
      response = await _client
          .post(endpoint, headers: _headersOf(token), body: utf8.encode(body))
          .timeout(limit);
    } on TimeoutException {
      throw RpcException(
        code: RpcErrorCode.timeout,
        message: 'Сервер не відповів протягом ${limit.inSeconds} с',
      );
    } on http.ClientException catch (e) {
      throw RpcException(
        code: RpcErrorCode.network,
        message: 'Немає з\'єднання з сервером $endpoint',
        data: e.message,
      );
    } on Exception catch (e) {
      // dart:io SocketException and friends on desktop.
      throw RpcException(
        code: RpcErrorCode.network,
        message: 'Немає з\'єднання з сервером $endpoint',
        data: e.toString(),
      );
    }

    final text = utf8.decode(response.bodyBytes, allowMalformed: true);
    Object? decoded;
    try {
      decoded = text.isEmpty ? null : jsonDecode(text);
    } on FormatException {
      decoded = null;
    }

    if (response.statusCode < 200 || response.statusCode >= 300) {
      // JSON-RPC servers may still put a proper error object into the body.
      if (decoded is Map && decoded['error'] != null) {
        final e = RpcException.fromJson(decoded['error']);
        // The server did not read the body because there was no live session:
        // report why the session ended, as for a batch.
        if (_withoutSession(e, token)) throw await _lostSession(e, token!);
        _report(RpcOutcome.failure(e), token);
        throw e;
      }
      throw RpcException(
        code: RpcErrorCode.badResponse,
        message: 'Сервер повернув HTTP ${response.statusCode}',
        data: text,
        httpStatus: response.statusCode,
      );
    }
    if (decoded == null) {
      throw RpcException(
        code: RpcErrorCode.badResponse,
        message: 'Сервер повернув відповідь, що не є JSON',
        data: text,
      );
    }
    return (decoded: decoded, token: token);
  }

  void close() {
    _client.close();
    unawaited(_authLost.close());
    unawaited(_retries.close());
  }
}

final _random = Random.secure();

/// A random UUID (version 4): the `requestId` of a call.
String newRequestId() {
  final b = List<int>.generate(16, (_) => _random.nextInt(256));
  b[6] = (b[6] & 0x0f) | 0x40;
  b[8] = (b[8] & 0x3f) | 0x80;
  final h = [for (final x in b) x.toRadixString(16).padLeft(2, '0')].join();
  return '${h.substring(0, 8)}-${h.substring(8, 12)}-${h.substring(12, 16)}-'
      '${h.substring(16, 20)}-${h.substring(20)}';
}
