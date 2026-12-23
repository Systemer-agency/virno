// requestId and the client's retries over a fake transport, with no real waits:
// the client sleeps through `sleep`.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import 'fake_transport.dart';

final _endpoint = Uri.parse('http://127.0.0.1:8080/rpc');
final _uuid = RegExp(
  r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
);

/// A client over [server] that records its waits instead of waiting.
({HttpRpcClient client, List<Duration> waits, List<RpcRetryState> states})
_client(
  FakeTransport server, {
  Duration? timeout,
  bool kindsUpFront = true,
  bool Function()? backgroundOf,
}) {
  final waits = <Duration>[];
  final client = HttpRpcClient(
    endpoint: _endpoint,
    client: server.client,
    backgroundOf: backgroundOf,
    timeout: timeout ?? const Duration(seconds: 60),
    methodKinds: kindsUpFront
        ? RpcMethodKinds.fromServerModule(FakeTransport.defaultServerModule)
        : null,
    sleep: (d) async => waits.add(d),
  );
  final states = <RpcRetryState>[];
  client.retries.listen(states.add);
  return (client: client, waits: waits, states: states);
}

const _short = Duration(milliseconds: 20);

void main() {
  group('requestId', () {
    test('every call carries a UUID of its own', () async {
      final server = FakeTransport();
      final c = _client(server).client;
      await c.call('doc.post', {'id': 'd1'});
      await c.call('doc.post', {'id': 'd1'});
      await c.call('system.info.get');
      final ids = [
        ...server.requestIds('doc.post'),
        ...server.requestIds('system.info.get'),
      ];
      expect(ids, everyElement(matches(_uuid)));
      expect(ids.toSet(), hasLength(3));
      expect(asJsonMap(server.calls('doc.post').first['params'])['id'], 'd1');
    });

    test('the caller\'s own requestId is kept', () async {
      final server = FakeTransport();
      await _client(server).client
          .call('doc.save', {'doc': <String, Object?>{}, 'requestId': 'r-1'});
      expect(server.requestIds('doc.save'), ['r-1']);
    });

    test('each item of a batch has its own requestId', () async {
      final server = FakeTransport();
      await _client(server).client.batch(const [
        RpcRequest('doc.get', {'id': 'a'}),
        RpcRequest('doc.get', {'id': 'b'}),
        RpcRequest('meta.reports'),
      ]);
      final ids = [
        ...server.requestIds('doc.get'),
        ...server.requestIds('meta.reports'),
      ];
      expect(ids, everyElement(matches(_uuid)));
      expect(ids.toSet(), hasLength(3));
    });
  });

  group('background calls (§5.8)', () {
    Object? markOf(JsonMap envelope) =>
        asJsonMap(envelope['params'])['background'];

    test('a call made without the person carries background: true; a call '
        'of the person carries nothing', () async {
      final server = FakeTransport();
      var away = true;
      final c = _client(server, backgroundOf: () => away).client;
      await c.call('session.list');
      away = false;
      await c.call('session.list');
      final calls = server.calls('session.list');
      expect(markOf(calls[0]), true);
      expect(asJsonMap(calls[1]['params']).containsKey('background'), isFalse);
      // The flag is a dispatcher param, like requestId.
      expect(server.requestIds('session.list'), everyElement(matches(_uuid)));
    });

    test('every item of a batch is marked, and the caller\'s own mark '
        'stays', () async {
      final server = FakeTransport();
      await _client(server, backgroundOf: () => true).client.batch(const [
        RpcRequest('doc.list', {'org': 'o1'}),
        RpcRequest('catalog.list', {'type': 'counterparty'}),
        RpcRequest('doc.get', {'id': 'a', 'background': false}),
      ]);
      expect(markOf(server.calls('doc.list').single), true);
      expect(markOf(server.calls('catalog.list').single), true);
      expect(markOf(server.calls('doc.get').single), false);
    });

    test('a repeat is marked as the call was, whatever the person does '
        'meanwhile', () async {
      final server = FakeTransport()
        ..on('doc.list', [
          FakeAnswer.drop,
          const FakeAnswer.result({'items': <Object?>[]}),
        ]);
      var away = true;
      final c = _client(
        server,
        backgroundOf: () {
          final now = away;
          away = false;
          return now;
        },
      ).client;
      await c.call('doc.list');
      final calls = server.calls('doc.list');
      expect(calls, hasLength(2));
      expect(calls.map(markOf), [true, true]);
      expect(server.requestIds('doc.list').toSet(), hasLength(1));
    });
  });

  group('engine calls and server reads', () {
    test('a repeat after a broken connection has the same requestId', () async {
      final server = FakeTransport()
        ..on('doc.post', [
          FakeAnswer.drop,
          const FakeAnswer.result({'status': 'POSTED'}),
        ]);
      final t = _client(server);
      expect(await t.client.call('doc.post', {'id': 'd1'}), {
        'status': 'POSTED',
      });
      final ids = server.requestIds('doc.post');
      expect(ids, hasLength(2));
      expect(ids[1], ids[0]);
      expect(t.waits, [const Duration(milliseconds: 500)]);
    });

    test('a read is repeated after no answer in time', () async {
      final server = FakeTransport()
        ..on('doc.list', [FakeAnswer.hang, const FakeAnswer.result([])])
        ..on('infobase.list', [FakeAnswer.hang, const FakeAnswer.result([])]);
      final c = _client(server, timeout: _short).client;
      expect(await c.call('doc.list', {'org': 'o'}), isEmpty);
      expect(await c.call('infobase.list'), isEmpty);
      expect(server.calls('doc.list'), hasLength(2));
      expect(server.calls('infobase.list'), hasLength(2));
      expect(
        server.requestIds('infobase.list').toSet(),
        hasLength(1),
        reason: 'a server-level read is repeated with the same id too',
      );
    });

    test('a proxy that lost the server (HTTP 503) is repeated', () async {
      final server = FakeTransport()
        ..on('doc.get', [
          const FakeAnswer.http(503),
          const FakeAnswer.result(1),
        ]);
      expect(await _client(server).client.call('doc.get', {'id': 'x'}), 1);
      expect(server.calls('doc.get'), hasLength(2));
    });

    test(
      'at most three repeats after 0.5, 1 and 2 s, then the error',
      () async {
        final server = FakeTransport()..on('doc.get', [FakeAnswer.drop]);
        final t = _client(server);
        await expectLater(
          t.client.call('doc.get', {'id': 'x'}),
          throwsA(
            isA<RpcException>().having(
              (e) => e.code,
              'code',
              RpcErrorCode.network,
            ),
          ),
        );
        expect(server.calls('doc.get'), hasLength(4));
        expect(HttpRpcClient.defaultRetryDelays, const [
          Duration(milliseconds: 500),
          Duration(seconds: 1),
          Duration(seconds: 2),
        ]);
        expect(t.waits, HttpRpcClient.defaultRetryDelays);
        expect(server.requestIds('doc.get').toSet(), hasLength(1));
      },
    );
  });

  group('1009 and the other errors', () {
    test('1009 is repeated with the wait the server asks for', () async {
      final server = FakeTransport()
        ..on('doc.save', [
          FakeAnswer.busy(retryAfterMs: 1500),
          FakeAnswer.busy(kind: 'UPGRADING'),
          const FakeAnswer.result({'id': 'd1'}),
        ]);
      final t = _client(server);
      expect(await t.client.call('doc.save', {'doc': <String, Object?>{}}), {
        'id': 'd1',
      });
      expect(server.requestIds('doc.save').toSet(), hasLength(1));
      expect(server.calls('doc.save'), hasLength(3));
      expect(t.waits, [
        const Duration(milliseconds: 1500),
        const Duration(seconds: 1),
      ]);
    });

    test('1009 UPGRADING is repeated for minutes, not three times: the server '
        'upgrades the base in the background after an update', () async {
      final server = FakeTransport()
        ..on('auth.user.list', [
          for (var i = 0; i < 10; i++)
            FakeAnswer.busy(kind: 'UPGRADING', retryAfterMs: 3000),
          const FakeAnswer.result({'users': <Object?>[]}),
        ]);
      final t = _client(server);
      expect(await t.client.call('auth.user.list', {'baseId': 'b'}), {
        'users': <Object?>[],
      });
      expect(server.calls('auth.user.list'), hasLength(11));
      expect(t.waits, List.filled(10, const Duration(seconds: 3)));
      expect(HttpRpcClient.upgradingRepeats, greaterThan(100));
    });

    test('a long wait asked by the server is capped', () async {
      final server = FakeTransport()
        ..on('doc.save', [
          FakeAnswer.busy(retryAfterMs: 120000),
          const FakeAnswer.result(1),
        ]);
      final t = _client(server);
      await t.client.call('doc.save', {'doc': <String, Object?>{}});
      expect(t.waits, [HttpRpcClient.maxRetryAfter]);
    });

    test('1001 is not repeated', () async {
      final server = FakeTransport()
        ..on('doc.save', [
          const FakeAnswer.error(1001, 'Вкажіть контрагента', {
            'kind': 'VALIDATION',
          }),
        ]);
      final t = _client(server);
      await expectLater(
        t.client.call('doc.save', {'doc': <String, Object?>{}}),
        throwsA(isA<RpcException>().having((e) => e.isValidation, 'v', true)),
      );
      expect(server.calls('doc.save'), hasLength(1));
      expect(t.waits, isEmpty);
      expect(t.states, isEmpty);
    });

    test('other answers of the server are not repeated either', () async {
      for (final code in [1004, 1005, 1007, -32603, -32601]) {
        final server = FakeTransport()
          ..on('doc.post', [FakeAnswer.error(code, 'x')]);
        await expectLater(
          _client(server).client.call('doc.post', {'id': 'd'}),
          throwsA(isA<RpcException>().having((e) => e.code, 'code', code)),
        );
        expect(server.calls('doc.post'), hasLength(1), reason: '$code');
      }
    });

    test('a bad answer (HTTP 500 without JSON-RPC) is not repeated', () async {
      final server = FakeTransport()
        ..on('doc.get', [const FakeAnswer.http(500)]);
      await expectLater(
        _client(server).client.call('doc.get', {'id': 'x'}),
        throwsA(isA<RpcException>()),
      );
      expect(server.calls('doc.get'), hasLength(1));
    });
  });

  group('server-level writes', () {
    test('infobase.create is not repeated after no answer in time', () async {
      final server = FakeTransport()..on('infobase.create', [FakeAnswer.hang]);
      final t = _client(server, timeout: _short);
      await expectLater(
        t.client.call('infobase.create', {'name': 'Б', 'template': 'empty'}),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', RpcErrorCode.unconfirmed)
              .having((e) => e.isUnconfirmed, 'isUnconfirmed', isTrue)
              .having(
                (e) => e.message,
                'message',
                'Не вдалося дочекатися відповіді сервера; перевірте результат',
              ),
        ),
      );
      expect(server.calls('infobase.create'), hasLength(1));
      expect(t.waits, isEmpty);
    });

    test('bug.report is not repeated after a broken connection', () async {
      final server = FakeTransport()..on('bug.report', [FakeAnswer.drop]);
      await expectLater(
        _client(server).client.call('bug.report', {'title': 't'}),
        throwsA(isA<RpcException>().having((e) => e.isUnconfirmed, 'u', true)),
      );
      expect(server.calls('bug.report'), hasLength(1));
    });

    test(
      'a client method without a published effect counts as a write',
      () async {
        final server = FakeTransport()..on('presence.set', [FakeAnswer.drop]);
        await expectLater(
          _client(server).client.call('presence.set', {'mode': 'VIEW'}),
          throwsA(
            isA<RpcException>().having((e) => e.isUnconfirmed, 'u', true),
          ),
        );
        expect(server.calls('presence.set'), hasLength(1));
      },
    );

    test('infobase.create is repeated after 1009: it did not start', () async {
      final server = FakeTransport()
        ..on('infobase.create', [
          FakeAnswer.busy(),
          const FakeAnswer.result({'id': 'b1'}),
        ]);
      final t = _client(server);
      expect(
        await t.client.call('infobase.create', {
          'name': 'Б',
          'template': 'empty',
        }),
        {'id': 'b1'},
      );
      expect(server.calls('infobase.create'), hasLength(2));
      expect(t.waits, [const Duration(milliseconds: 500)]);
    });
  });

  group('the kinds of the methods come from the server', () {
    test(
      'read once from api.module {code: server} after the first answer',
      () async {
        final server = FakeTransport()
          ..on('infobase.create', [FakeAnswer.hang]);
        final t = _client(server, timeout: _short, kindsUpFront: false);
        await t.client.call('infobase.list');
        await pumpEventQueue();
        final asked = server.calls('api.module');
        expect(asked, hasLength(1));
        expect(asJsonMap(asked.single['params'])['code'], 'server');
        await expectLater(
          t.client.call('infobase.create', {'name': 'Б', 'template': 'empty'}),
          throwsA(
            isA<RpcException>().having((e) => e.isUnconfirmed, 'u', true),
          ),
        );
        expect(server.calls('infobase.create'), hasLength(1));
        expect(server.calls('api.module'), hasLength(1));
      },
    );

    test('an engine write is repeated: the engine keeps its result', () async {
      final server = FakeTransport()
        ..on('doc.post', [FakeAnswer.hang, const FakeAnswer.result(1)]);
      final t = _client(server, timeout: _short, kindsUpFront: false);
      expect(await t.client.call('doc.post', {'id': 'd'}), 1);
      expect(server.calls('api.module'), hasLength(1));
      expect(server.requestIds('doc.post').toSet(), hasLength(1));
    });

    test('unknown kinds: a lost answer is not repeated', () async {
      final server = FakeTransport()
        ..on('api.module', [const FakeAnswer.error(-32601, 'Немає методу')])
        ..on('doc.list', [FakeAnswer.drop]);
      final t = _client(server, kindsUpFront: false);
      await expectLater(
        t.client.call('doc.list'),
        throwsA(
          isA<RpcException>().having(
            (e) => e.code,
            'code',
            RpcErrorCode.network,
          ),
        ),
      );
      expect(server.calls('doc.list'), hasLength(1));
    });

    test('a module without methods is not taken for the kinds', () {
      expect(
        () => RpcMethodKinds.fromServerModule({'code': 'server'}),
        throwsFormatException,
      );
      final kinds = RpcMethodKinds.fromServerModule(
        FakeTransport.defaultServerModule,
      );
      expect(kinds.of('infobase.create'), RpcRepeat.onlyBusy);
      expect(kinds.of('infobase.list'), RpcRepeat.always);
      expect(kinds.of('session.end'), RpcRepeat.onlyBusy);
      expect(kinds.of('presence.set'), RpcRepeat.onlyBusy);
      expect(kinds.of('doc.post'), RpcRepeat.always);
    });
  });

  group('batch', () {
    test('a 1009 item is repeated alone with its own requestId', () async {
      final server = FakeTransport()
        ..on('doc.post', [FakeAnswer.busy(), const FakeAnswer.result('p')]);
      final out = await _client(server).client.batch(const [
        RpcRequest('doc.get', {'id': 'a'}),
        RpcRequest('doc.post', {'id': 'b'}),
      ]);
      expect(out[0].value, {
        'echo': {'id': 'a', 'requestId': server.requestIds('doc.get').single},
      });
      expect(out[1].value, 'p');
      expect(server.httpRequests, 2);
      expect(server.calls('doc.get'), hasLength(1));
      final posts = server.requestIds('doc.post');
      expect(posts, hasLength(2));
      expect(posts[1], posts[0]);
    });

    test('a lost batch is repeated whole with the same ids', () async {
      final server = FakeTransport()
        ..on('doc.get', [FakeAnswer.drop, const FakeAnswer.result(1)]);
      final out = await _client(server).client.batch(const [
        RpcRequest('doc.get', {'id': 'a'}),
        RpcRequest('meta.reports'),
      ]);
      expect(out[0].value, 1);
      expect(server.httpRequests, 2);
      final a = server.requestIds('doc.get');
      final b = server.requestIds('meta.reports');
      expect(a[1], a[0]);
      expect(b[1], b[0]);
      expect(a[0], isNot(b[0]));
    });

    test('a lost batch with a server-level write is not repeated', () async {
      final server = FakeTransport()..on('infobase.copy', [FakeAnswer.drop]);
      await expectLater(
        _client(server).client.batch(const [
          RpcRequest('infobase.list'),
          RpcRequest('infobase.copy', {'id': 'b'}),
        ]),
        throwsA(isA<RpcException>().having((e) => e.isUnconfirmed, 'u', true)),
      );
      expect(server.httpRequests, 1);
    });
  });

  group('the states for the status line', () {
    test('waiting before each repeat, then done', () async {
      final server = FakeTransport()
        ..on('doc.save', [
          FakeAnswer.busy(),
          FakeAnswer.drop,
          const FakeAnswer.result(1),
        ]);
      final t = _client(server);
      await t.client.call('doc.save', {'doc': <String, Object?>{}});
      await pumpEventQueue();
      final rid = server.requestIds('doc.save').first;
      expect(t.states, hasLength(3));
      final [first, second, last] = t.states;
      expect(first.done, isFalse);
      expect(first.method, 'doc.save');
      expect(first.requestId, rid);
      expect(first.attempt, 1);
      expect(first.wait, const Duration(milliseconds: 500));
      expect(first.busy, isTrue);
      expect(second.attempt, 2);
      expect(second.wait, const Duration(seconds: 1));
      expect(second.busy, isFalse);
      expect(second.cause!.code, RpcErrorCode.network);
      expect(last.done, isTrue);
      expect(last.failed, isFalse);
      expect(last.attempt, 2);
      expect(last.requestId, rid);
    });

    test('the last state of repeats that did not help is failed', () async {
      final server = FakeTransport()..on('doc.get', [FakeAnswer.busy()]);
      final t = _client(server);
      await expectLater(
        t.client.call('doc.get', {'id': 'x'}),
        throwsA(isA<RpcException>().having((e) => e.isBusy, 'busy', true)),
      );
      await pumpEventQueue();
      expect(t.states.where((s) => !s.done), hasLength(3));
      expect(t.states.last.done, isTrue);
      expect(t.states.last.failed, isTrue);
      expect(t.states.last.attempt, RpcRetryState.maxRetries);
    });

    test('a call that succeeds at once reports nothing', () async {
      final t = _client(FakeTransport());
      await t.client.call('doc.get', {'id': 'x'});
      await pumpEventQueue();
      expect(t.states, isEmpty);
    });
  });
}
