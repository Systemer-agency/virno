// The helper of the program (`features/helper/`) in the tests: a server with a
// language model whose answers the test writes, and the transports of the
// helper over it.
import 'dart:async';

import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/helper/helper_api.dart';
import 'package:oblik/features/helper/helper_habits.dart';

import 'fake_rpc.dart';
import 'fixtures_auth.dart';

/// The provider and the model of [HelperServer].
const helperProvider = 'model.example';
const helperModel = 'example/model';

/// An answer of the model (`helper.reply`).
JsonMap helperAnswer(String text, {String end = 'ANSWER'}) => {
  'text': text,
  'calls': <Object?>[],
  'turn': '{"answer":"$text"}',
  'end': end,
};

/// The model asks to read: each call is the name of the tool with its
/// arguments; the ids are `call-0`, `call-1`….
JsonMap helperCalls(List<(String, JsonMap?)> calls) => {
  'text': '',
  'calls': [
    for (final (i, (tool, arguments)) in calls.indexed)
      {'id': 'call-$i', 'tool': tool, 'arguments': ?arguments},
  ],
  'turn': '{"calls":${calls.length}}',
  'end': 'CALLS',
};

/// A server with a language model over [rpc], where Олег is signed in.
class HelperServer {
  HelperServer(FakeRpc rpc, {bool model = true})
    : rpc = withAuth(rpc, signedIn: olegId) {
    if (model) {
      final status = rpc.handlerOf('auth.status.get')!;
      rpc.on(
        'auth.status.get',
        (p) async => {
          ...asJsonMap(await status(p)),
          'extensions': {
            'helper': {'provider': helperProvider, 'model': helperModel},
          },
        },
      );
    }
    rpc
      ..on('helper.reply', (_) {
        final answer = _answers.removeAt(0);
        return answer is RpcException
            ? throw answer
            : answer as FutureOr<Object?>;
      })
      ..on('session.agentToken.create', (_) => {'token': 'read-${++_issued}'});
  }

  final FakeRpc rpc;

  /// The clock of the person: midday, until a test moves it.
  DateTime now = DateTime(2026, 3, 20, 12);

  /// What the model answers, in turn: a [JsonMap] or an [RpcException].
  void answers(List<Object> all) => _answers.addAll(all);

  /// The model answers when the test says so.
  Completer<JsonMap> answersLater() {
    final later = Completer<JsonMap>();
    _answers.add(later.future);
    return later;
  }

  final _answers = <Object>[];
  int _issued = 0;

  /// The calls made with the token that only reads, each with its token.
  final read = <(String? token, String method)>[];

  /// The conversation as the last `helper.reply` sent it.
  List<JsonMap> get sent => [
    for (final m
        in rpc.lastParams('helper.reply')['messages']! as List<Object?>)
      asJsonMap(m),
  ];

  /// The tokens the server has forgotten: a call with one is refused.
  final forgotten = <String>{};

  HelperTransport get transport =>
      (person: rpc, reader: (token) => _Reader(this, token));

  /// The providers of the program with this server: for `pumpApp`.
  List<Override> get overrides => [
    helperTransportProvider.overrideWithValue(transport),
    // The helper says nothing first at night, when the tests may run too.
    helperClockProvider.overrideWithValue(() => now),
  ];

  /// The store of the client with Олег signed in, and what he allowed the
  /// helper ([consent]: `questions`, `data` or nothing yet).
  Map<String, String> store({String? consent}) => {
    'session.period': '2026-03',
    'helper.consent.$helperProvider.$olegId@${ServerConfig.defaultUrl}':
        ?consent,
  };
}

/// The transport with the token that only reads.
class _Reader implements Rpc {
  _Reader(this._server, this._token);

  final HelperServer _server;
  final String? Function() _token;

  @override
  Future<Object?> call(String method, [JsonMap? params]) {
    final token = _token();
    _server.read.add((token, method));
    if (_server.forgotten.contains(token)) {
      return Future.error(auth1007('SESSION_ENDED'));
    }
    return _server.rpc.call(method, params);
  }

  @override
  Future<List<RpcOutcome>> batch(List<RpcRequest> requests) =>
      throw UnsupportedError('the helper sends no batches');
}
