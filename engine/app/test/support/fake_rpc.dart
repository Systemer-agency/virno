import 'dart:async';
import 'dart:convert';

import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/validation/validation_errors.dart';

typedef RpcHandler = FutureOr<Object?> Function(JsonMap params);

/// Recorded call.
class RecordedCall {
  const RecordedCall(this.method, this.params);

  final String method;
  final JsonMap params;

  @override
  String toString() => '$method ${jsonEncode(params)}';
}

/// An in-memory [Rpc] for tests. Results are JSON round-tripped so that the
/// client sees exactly what a real server would send, and the recorded params
/// are what would go over the wire.
///
/// The session token travels outside the params (in a header): the fake does
/// not send it, but a handler that throws 1007 is reported on [authLost] with
/// the token the call was made with ([tokenOf], read when the call starts), as
/// the HTTP client does. Unlike the HTTP client, the fake reports every 1007,
/// including a `FORBIDDEN` rejection of the call: the login state must tell a
/// rejection from the loss of the session itself
/// (`AuthController._onAuthLost`). The repeats the HTTP client reports
/// ([RetryTransport]) are reported by the test itself ([tellRetry]).
class FakeRpc implements Rpc, AuthTransport, RetryTransport, ExitTransport {
  /// The call log a bug report reads (`ClientDiagnostics.instance`): when
  /// set, every call is recorded there as the HTTP client records it (the
  /// parameters only).
  ClientDiagnostics? diagnostics;

  /// The client's session token (`pumpApp` wires it to `sessionTokenProvider`);
  /// `null` means calls are made without one.
  String? Function()? tokenOf;

  final _handlers = <String, RpcHandler>{};
  final calls = <RecordedCall>[];

  /// The calls sent as the page went away ([ExitTransport]): no handler,
  /// no answer.
  final exitCalls = <RecordedCall>[];

  @override
  void callOnExit(String method, JsonMap params) =>
      exitCalls.add(RecordedCall(method, params));
  final _authLost = StreamController<AuthLost>.broadcast();

  @override
  Stream<AuthLost> get authLost => _authLost.stream;

  final _retries = StreamController<RpcRetryState>.broadcast();

  @override
  Stream<RpcRetryState> get retries => _retries.stream;

  /// Tells a state of a repeated call, as the HTTP client does.
  void tellRetry(RpcRetryState state) => _retries.add(state);

  /// Registers [handler] for [method] (replaces a previous one).
  void on(String method, RpcHandler handler) => _handlers[method] = handler;

  /// The handler registered for [method], to wrap it in a test.
  RpcHandler? handlerOf(String method) => _handlers[method];

  void onValue(String method, Object? value) =>
      _handlers[method] = (_) => value;

  void onError(String method, RpcException error) =>
      _handlers[method] = (_) => throw error;

  List<JsonMap> paramsOf(String method) => [
    for (final c in calls)
      if (c.method == method) c.params,
  ];

  int count(String method) => paramsOf(method).length;

  JsonMap lastParams(String method) {
    final all = paramsOf(method);
    if (all.isEmpty) {
      throw StateError('Метод $method не викликався. Виклики: $calls');
    }
    return all.last;
  }

  void clearCalls() => calls.clear();

  /// The parts of `meta.model` and the methods that return them: a test that
  /// registers no `meta.model` gets a model built from the handlers of these
  /// methods (the server builds it from the same elements), so a
  /// `meta.documentTypes` fixture reaches the model.
  static const modelParts = {
    'documentTypes': 'meta.documentTypes',
    'catalogTypes': 'meta.catalogTypes',
    'reports': 'meta.reports',
    'registers': 'meta.registers',
    'infoRegisters': 'meta.infoRegisters',
    'subcontoKinds': 'meta.subcontoKinds',
    'closingSteps': 'meta.closingSteps',
    'policyOptions': 'meta.policyOptions',
  };

  /// `meta.model` built from the handlers of [modelParts]; `null` if there are
  /// none.
  RpcHandler? get _modelOfParts {
    if (!modelParts.values.any(_handlers.containsKey)) return null;
    return (_) async => {
      // The code of the national currency, as the server names it.
      'nationalCurrency': 'UAH',
      for (final MapEntry(key: part, value: method) in modelParts.entries)
        part: switch (_handlers[method]) {
          final h? => await h(<String, Object?>{}),
          null => const <Object?>[],
        },
    };
  }

  /// The `etag` of [value] (a hash of its JSON, as the server hashes the
  /// bytes of the answer).
  static String etagOf(Object? value) =>
      'e1:${jsonEncode(value).hashCode.toRadixString(16)}';

  /// The artifact protocol: a call with `ifNoneMatch` gets `{etag, value}`, or
  /// `{notModified: true, etag}` when `ifNoneMatch` is the `etag` of the
  /// response, regardless of the handler, like every artifact method of the
  /// server. A handler that already answers in the protocol (`etag`) is taken
  /// as it is.
  static Object? _artifact(JsonMap params, Object? result) {
    final asked = params['ifNoneMatch'];
    if (asked is! String) return result;
    if (result is Map && result['etag'] is String) return result;
    final etag = etagOf(result);
    return asked == etag
        ? {'notModified': true, 'etag': etag}
        : {'etag': etag, 'value': result};
  }

  @override
  Future<Object?> call(String method, [JsonMap? params]) async {
    final wireParams = params == null
        ? <String, Object?>{}
        : asJsonMap(jsonDecode(jsonEncode(params)));
    calls.add(RecordedCall(method, wireParams));
    final token = tokenOf?.call();
    final handler =
        _handlers[method] ?? (method == 'meta.model' ? _modelOfParts : null);
    if (handler == null) {
      throw RpcException(
        code: RpcErrorCode.methodNotFound,
        message: 'Метод «$method» не підтримується (FakeRpc)',
      );
    }
    final startedAt = DateTime.now();
    final session = diagnostics?.session;
    try {
      final result = _artifact(wireParams, await handler(wireParams));
      _log(method, params, startedAt, session: session);
      return jsonDecode(jsonEncode(result));
    } on RpcException catch (e) {
      _log(method, params, startedAt, error: e, session: session);
      if (e.isAuth) _authLost.add(AuthLost(e, token: token));
      rethrow;
    }
  }

  void _log(
    String method,
    JsonMap? params,
    DateTime startedAt, {
    RpcException? error,
    int? session,
  }) => diagnostics?.recordCall(
    method: method,
    params: params,
    startedAt: startedAt,
    session: session,
    duration: Duration.zero,
    errorCode: error?.code,
    errorMessage: error?.message,
    errorKind: error?.kind,
    errorFields: error == null ? const [] : ValidationErrors.of(error).all,
  );

  /// The sizes of the sent batches, in order.
  final batchSizes = <int>[];

  /// A failure of a whole batch (the connection or the server): when it returns
  /// an error for [requests], [batch] throws it.
  RpcException? Function(List<RpcRequest> requests)? failBatch;

  @override
  Future<List<RpcOutcome>> batch(List<RpcRequest> requests) async {
    batchSizes.add(requests.length);
    if (failBatch?.call(requests) case final e?) throw e;
    final out = <RpcOutcome>[];
    for (final r in requests) {
      try {
        out.add(RpcOutcome.success(await call(r.method, r.params)));
      } on RpcException catch (e) {
        out.add(RpcOutcome.failure(e));
      }
    }
    return out;
  }
}
