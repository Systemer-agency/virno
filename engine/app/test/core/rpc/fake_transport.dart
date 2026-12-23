import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:oblik/core/json.dart';

/// What the fake server does with one call.
sealed class FakeAnswer {
  const FakeAnswer();

  /// `{"result": value}`.
  const factory FakeAnswer.result(Object? value) = _Result;

  /// `{"error": {code, message, data}}`.
  const factory FakeAnswer.error(int code, String message, [Object? data]) =
      _Error;

  /// 1009 (`data.kind: BUSY`, `retryAfterMs` when given).
  factory FakeAnswer.busy({int? retryAfterMs, String kind = 'BUSY'}) =>
      FakeAnswer.error(1009, 'База зайнята іншою операцією. Спробуйте ще раз', {
        'kind': kind,
        'retryAfterMs': ?retryAfterMs,
      });

  /// The connection breaks: the whole HTTP request fails.
  static const FakeAnswer drop = _Drop();

  /// No answer at all: the client's timeout fires.
  static const FakeAnswer hang = _Hang();

  /// A proxy in front of the server answers HTTP [status] with HTML.
  const factory FakeAnswer.http(int status) = _Http;
}

class _Result extends FakeAnswer {
  const _Result(this.value);
  final Object? value;
}

class _Error extends FakeAnswer {
  const _Error(this.code, this.message, [this.data]);
  final int code;
  final String message;
  final Object? data;
}

class _Drop extends FakeAnswer {
  const _Drop();
}

class _Hang extends FakeAnswer {
  const _Hang();
}

class _Http extends FakeAnswer {
  const _Http(this.status);
  final int status;
}

/// A fake JSON-RPC server behind `http.Client` for `HttpRpcClient`: it answers
/// each method by its script (the responses in turn, the last one repeating; a
/// method without a script echoes its params) and remembers every request.
///
/// Unless scripted, `api.module {code: "server"}` answers [serverModule]: the
/// server-level methods of a small server (`infobase.create` writes,
/// `infobase.list` reads …).
class FakeTransport {
  FakeTransport({JsonMap? serverModule})
    : serverModule = serverModule ?? defaultServerModule;

  /// The kinds of the server-level methods, as the server publishes them.
  static const JsonMap defaultServerModule = {
    'apiHash': 'h',
    'code': 'server',
    'methods': [
      {
        'name': 'infobase.create',
        'summary': '',
        'kind': 'ADMIN',
        'effect': 'ADMIN',
      },
      {
        'name': 'infobase.copy',
        'summary': '',
        'kind': 'ADMIN',
        'effect': 'ADMIN',
      },
      {
        'name': 'infobase.list',
        'summary': '',
        'kind': 'QUERY',
        'effect': 'NONE',
      },
      {
        'name': 'session.end',
        'summary': '',
        'kind': 'COMMAND',
        'effect': 'ACCESS',
      },
      {
        'name': 'bug.report',
        'summary': '',
        'kind': 'COMMAND',
        'effect': 'EXTERNAL',
      },
    ],
    'clientMethods': ['presence.set'],
  };

  final JsonMap serverModule;
  final _scripts = <String, List<FakeAnswer>>{};

  /// Every HTTP request: a JSON-RPC envelope or a list of them (a batch).
  final requests = <Object?>[];

  /// Scripts the answers to [method], one per call.
  void on(String method, List<FakeAnswer> answers) =>
      _scripts[method] = [...answers];

  /// The envelopes of the calls of [method], whether single or batched, in
  /// order.
  List<JsonMap> calls(String method) => [
    for (final r in requests)
      for (final e in r is List ? r : [r])
        if (asJsonMap(e)['method'] == method) asJsonMap(e),
  ];

  /// The `requestId` of each call of [method].
  List<Object?> requestIds(String method) => [
    for (final c in calls(method)) asJsonMap(c['params'])['requestId'],
  ];

  /// How many HTTP requests went to the server.
  int get httpRequests => requests.length;

  late final http.Client client = MockClient(_handle);

  FakeAnswer _next(String method, JsonMap params) {
    final script = _scripts[method];
    if (script == null || script.isEmpty) {
      return FakeAnswer.result(
        method == 'api.module' ? serverModule : {'echo': params},
      );
    }
    return script.length == 1 ? script.first : script.removeAt(0);
  }

  Future<http.Response> _handle(http.Request request) async {
    final body = jsonDecode(request.body);
    requests.add(body);
    final items = body is List ? body : [body];
    final answers = [
      for (final e in items)
        (
          asJsonMap(e)['id'],
          _next(
            asJsonMap(e)['method']! as String,
            asJsonMap(asJsonMap(e)['params'] ?? const <String, Object?>{}),
          ),
        ),
    ];
    for (final (_, a) in answers) {
      switch (a) {
        case _Drop():
          throw http.ClientException('Connection reset by peer', request.url);
        case _Hang():
          return Completer<http.Response>().future;
        case _Http(:final status):
          return http.Response('<html>$status</html>', status);
        case _Result() || _Error():
      }
    }
    final out = [
      for (final (id, a) in answers)
        {
          'jsonrpc': '2.0',
          'id': id,
          if (a case _Result(:final value)) 'result': value,
          if (a case _Error(:final code, :final message, :final data))
            'error': {'code': code, 'message': message, 'data': ?data},
        },
    ];
    return http.Response.bytes(
      utf8.encode(jsonEncode(body is List ? out : out.single)),
      200,
      headers: {'content-type': 'application/json; charset=utf-8'},
    );
  }
}
