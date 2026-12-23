import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/local_token.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

void main() {
  final endpoint = Uri.parse('http://127.0.0.1:8080/rpc');

  http.Response json(Object body, [int status = 200]) => http.Response.bytes(
    utf8.encode(jsonEncode(body)),
    status,
    headers: {'content-type': 'application/json; charset=utf-8'},
  );

  group('access token of the local clients', () {
    // engine/crates/server/src/local_token.rs: «this computer» only with it
    Future<Map<String, String>> headersOf(
      HttpRpcClient Function(http.Client) make,
    ) async {
      late Map<String, String> seen;
      final client = make(
        MockClient((req) async {
          seen = req.headers;
          final body = asJsonMap(jsonDecode(req.body));
          return json({'jsonrpc': '2.0', 'id': body['id'], 'result': null});
        }),
      );
      await client.call('auth.status.get');
      return seen;
    }

    test('goes with every request, beside the session token', () async {
      final token = 'A' * 43;
      final seen = await headersOf(
        (c) => HttpRpcClient(
          endpoint: endpoint,
          client: c,
          methodKinds: const RpcMethodKinds(),
          tokenOf: () => 'local.secret',
          localToken: token,
        ),
      );
      expect(seen[localTokenHeader], token);
      expect(seen['Authorization'], 'Bearer local.secret');
    });

    test('is not sent when the client has none', () async {
      final seen = await headersOf(
        (c) => HttpRpcClient(
          endpoint: endpoint,
          client: c,
          methodKinds: const RpcMethodKinds(),
        ),
      );
      expect(seen.containsKey(localTokenHeader), isFalse);
      expect(seen.containsKey('Authorization'), isFalse);
    });

    test('only a text ledgerd makes is taken for a token', () {
      expect(validLocalToken('A' * 43), 'A' * 43);
      expect(validLocalToken('aZ09-_' * 8), 'aZ09-_' * 8);
      for (final bad in [null, '', 'A' * 42, 'A' * 129, '${'A' * 42} ']) {
        expect(validLocalToken(bad), isNull, reason: '$bad');
      }
    });
  });

  group('single call', () {
    test('sends a JSON-RPC 2.0 envelope and returns result', () async {
      late http.Request seen;
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async {
          seen = req;
          final body = asJsonMap(jsonDecode(req.body));
          return json({
            'jsonrpc': '2.0',
            'id': body['id'],
            'result': {'items': <Object?>[], 'total': 0},
          });
        }),
      );
      final result = await client.call('doc.list', {'org': 'o1', 'limit': 100});
      expect(seen.method, 'POST');
      expect(seen.url, endpoint);
      expect(seen.headers['Content-Type'], startsWith('application/json'));
      final body = asJsonMap(jsonDecode(seen.body));
      expect(body['jsonrpc'], '2.0');
      expect(body['method'], 'doc.list');
      final params = asJsonMap(body['params']);
      expect(params['org'], 'o1');
      expect(params['limit'], 100);
      expect(params.keys, unorderedEquals(['org', 'limit', 'requestId']));
      expect(body['id'], isA<int>());
      expect(result, {'items': <Object?>[], 'total': 0});
    });

    test(
      'without params sends only requestId and uses increasing ids',
      () async {
        final ids = <Object?>[];
        final client = HttpRpcClient(
          endpoint: endpoint,
          methodKinds: const RpcMethodKinds(),
          client: MockClient((req) async {
            final body = asJsonMap(jsonDecode(req.body));
            ids.add(body['id']);
            expect(asJsonMap(body['params']).keys, ['requestId']);
            return json({'jsonrpc': '2.0', 'id': body['id'], 'result': null});
          }),
        );
        await client.call('system.info.get');
        await client.call('system.info.get');
        expect(ids, [1, 2]);
      },
    );

    test('Ukrainian text survives UTF-8 both ways', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async {
          final body = asJsonMap(jsonDecode(utf8.decode(req.bodyBytes)));
          return json({
            'jsonrpc': '2.0',
            'id': body['id'],
            'result': asJsonMap(body['params'])['name'],
          });
        }),
      );
      expect(
        await client.call('echo', {'name': 'ТОВ «Альфа» — ґудзики'}),
        'ТОВ «Альфа» — ґудзики',
      );
    });

    test('maps error object to RpcException with field messages', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async {
          final body = asJsonMap(jsonDecode(req.body));
          return json({
            'jsonrpc': '2.0',
            'id': body['id'],
            'error': {
              'code': 1001,
              'message': 'Документ містить помилки',
              'data': {
                'kind': 'VALIDATION',
                'messages': [
                  {
                    'field': 'goods[2].qty',
                    'message': 'Кількість має бути > 0',
                  },
                  {'field': 'counterparty', 'message': 'Вкажіть контрагента'},
                ],
              },
            },
          });
        }),
      );
      try {
        await client.call('doc.save', {'doc': <String, Object?>{}});
        fail('expected RpcException');
      } on RpcException catch (e) {
        expect(e.code, RpcErrorCode.validation);
        expect(e.isValidation, isTrue);
        expect(e.message, 'Документ містить помилки');
        expect(e.kind, 'VALIDATION');
        expect(e.messages.map((m) => m.field), [
          'goods[2].qty',
          'counterparty',
        ]);
        expect(e.messagesFor('goods[2].qty'), ['Кількість має бути > 0']);
      }
    });

    test(
      'period locked error keeps code and default message when empty',
      () async {
        final client = HttpRpcClient(
          endpoint: endpoint,
          client: MockClient((req) async {
            final body = asJsonMap(jsonDecode(req.body));
            return json({
              'jsonrpc': '2.0',
              'id': body['id'],
              'error': {'code': 1002, 'message': ''},
            });
          }),
        );
        await expectLater(
          client.call('doc.post', {'id': 'x'}),
          throwsA(
            isA<RpcException>()
                .having((e) => e.isPeriodLocked, 'isPeriodLocked', isTrue)
                .having(
                  (e) => e.message,
                  'message',
                  'Період закритий для змін',
                ),
          ),
        );
      },
    );

    test('HTTP 500 with JSON-RPC error body is still a typed error', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient(
          (req) async => json({
            'jsonrpc': '2.0',
            'id': 1,
            'error': {'code': -32603, 'message': 'Збій бази'},
          }, 500),
        ),
      );
      await expectLater(
        client.call('x'),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', -32603)
              .having((e) => e.message, 'message', 'Збій бази'),
        ),
      );
    });

    test('HTTP 502 with HTML body is a bad response', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient(
          (req) async => http.Response('<html>Bad gateway</html>', 502),
        ),
      );
      await expectLater(
        client.call('x'),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', RpcErrorCode.badResponse)
              .having((e) => e.message, 'message', contains('502'))
              .having((e) => e.httpStatus, 'httpStatus', 502)
              .having((e) => e.isLostInTransit, 'isLostInTransit', isTrue)
              .having((e) => e.isTransport, 'isTransport', isTrue),
        ),
      );
    });

    test('invalid JSON body', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async => http.Response('{oops', 200)),
      );
      await expectLater(
        client.call('x'),
        throwsA(
          isA<RpcException>().having(
            (e) => e.code,
            'code',
            RpcErrorCode.badResponse,
          ),
        ),
      );
    });

    test('response without result nor error', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async => json({'jsonrpc': '2.0', 'id': 1})),
      );
      await expectLater(client.call('x'), throwsA(isA<RpcException>()));
    });

    test('network failure becomes RpcErrorCode.network', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient(
          (req) async =>
              throw http.ClientException('Connection refused', req.url),
        ),
      );
      await expectLater(
        client.call('x'),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', RpcErrorCode.network)
              .having(
                (e) => e.message,
                'message',
                contains('Немає з\'єднання'),
              ),
        ),
      );
    });

    test('timeout becomes RpcErrorCode.timeout', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        timeout: const Duration(milliseconds: 20),
        client: MockClient((req) => Completer<http.Response>().future),
      );
      await expectLater(
        client.call('x'),
        throwsA(
          isA<RpcException>().having(
            (e) => e.code,
            'code',
            RpcErrorCode.timeout,
          ),
        ),
      );
    });

    test(
      'a step of filling a demo base waits longer than the timeout',
      () async {
        final client = HttpRpcClient(
          endpoint: endpoint,
          timeout: const Duration(milliseconds: 20),
          client: MockClient((req) async {
            await Future<void>.delayed(const Duration(milliseconds: 80));
            return http.Response(
              '{"jsonrpc":"2.0","id":1,"result":{"ok":true}}',
              200,
            );
          }),
        );
        expect(await client.call('infobase.demo.extend', {'id': 'b'}), {
          'ok': true,
        });
        expect(
          HttpRpcClient.longCalls['infobase.demo.extend'],
          const Duration(minutes: 5),
        );
        // Closing one month of a full database is atomic and takes up to two
        // minutes on a slow machine.
        for (final m in [
          'closing.plan.step',
          'closing.afterUpdate.step',
          'policy.set',
        ]) {
          expect(
            HttpRpcClient.longCalls[m],
            greaterThanOrEqualTo(const Duration(minutes: 5)),
            reason: m,
          );
        }
      },
    );
  });

  group('batch', () {
    test('empty batch does not hit the network', () async {
      var hits = 0;
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async {
          hits++;
          return json([]);
        }),
      );
      expect(await client.batch(const []), isEmpty);
      expect(hits, 0);
    });

    test('results follow request order even if the server reorders', () async {
      late List<Object?> sent;
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async {
          sent = asJsonList(jsonDecode(req.body));
          final responses = [
            for (final r in sent)
              {
                'jsonrpc': '2.0',
                'id': asJsonMap(r)['id'],
                if (asJsonMap(r)['method'] == 'fail')
                  'error': {'code': 1004, 'message': 'Не знайдено'}
                else
                  'result': asJsonMap(r)['method'],
              },
          ];
          return json(responses.reversed.toList());
        }),
      );
      final out = await client.batch(const [
        RpcRequest('meta.catalogTypes'),
        RpcRequest('fail', {'id': 'x'}),
        RpcRequest('meta.reports'),
      ]);
      expect(sent, hasLength(3));
      expect(sent.map((e) => asJsonMap(e)['id']).toSet(), hasLength(3));
      expect(out[0].value, 'meta.catalogTypes');
      expect(out[1].isError, isTrue);
      expect(out[1].error!.isNotFound, isTrue);
      expect(() => out[1].valueOrThrow, throwsA(isA<RpcException>()));
      expect(out[2].value, 'meta.reports');
    });

    test('missing response for a call is reported per call', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient((req) async {
          final first = asJsonMap(asJsonList(jsonDecode(req.body)).first);
          return json([
            {'jsonrpc': '2.0', 'id': first['id'], 'result': 1},
          ]);
        }),
      );
      final out = await client.batch(const [RpcRequest('a'), RpcRequest('b')]);
      expect(out[0].value, 1);
      expect(out[1].error!.code, RpcErrorCode.badResponse);
      expect(out[1].error!.message, contains('«b»'));
    });

    test('a single error object for the whole batch throws', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        client: MockClient(
          (req) async => json({
            'jsonrpc': '2.0',
            'id': null,
            'error': {'code': -32600, 'message': 'Некоректний пакет'},
          }),
        ),
      );
      await expectLater(
        client.batch(const [RpcRequest('a')]),
        throwsA(isA<RpcException>().having((e) => e.code, 'code', -32600)),
      );
    });

    // The cards of «Головна» request six reports in one batch. After the
    // session has ended elsewhere (a password changed in another tab), the
    // server does not read a batch that long without a live session, so the
    // client reports it as the 1007 of a single call, with the reason that a
    // light probe gives.
    final reports = <RpcRequest>[
      for (var i = 0; i < 6; i++) RpcRequest('report.run', {'code': 'r'}),
    ];
    final tooLarge = {
      'jsonrpc': '2.0',
      'id': null,
      'error': {
        'code': -32600,
        'message': 'Пакет без сеансу',
        'data': {'kind': 'BATCH_TOO_LARGE_WITHOUT_SESSION', 'maxItems': 4},
      },
    };

    test('a batch refused without a session ends the session with the reason '
        'of a probe', () async {
      final probes = <String>[];
      final client = HttpRpcClient(
        endpoint: endpoint,
        tokenOf: () => 'baza-a.old',
        client: MockClient((req) async {
          final body = jsonDecode(req.body);
          if (body is List) return json(tooLarge);
          final call = asJsonMap(body);
          probes.add(call['method']! as String);
          return json({
            'jsonrpc': '2.0',
            'id': call['id'],
            'error': {
              'code': 1007,
              'message': 'Пароль змінено. Увійдіть з новим паролем',
              'data': {'kind': 'SESSION_ENDED', 'reason': 'PASSWORD_CHANGED'},
            },
          });
        }),
      );
      final lost = <AuthLost>[];
      final sub = client.authLost.listen(lost.add);
      await expectLater(
        client.batch(reports),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', 1007)
              .having((e) => e.isSessionLost, 'lost', isTrue),
        ),
      );
      await Future<void>.delayed(Duration.zero);
      expect(probes, ['changes.since']);
      expect(lost, hasLength(1));
      expect(lost.single.token, 'baza-a.old');
      expect(asJsonMap(lost.single.error.data)['reason'], 'PASSWORD_CHANGED');
      await sub.cancel();
    });

    // A body over the limit, sent without a session (a bank statement import
    // after the session ended elsewhere), is rejected with HTTP 413 and the
    // kind of the body; as with a batch, it is reported as the 1007 of one
    // call.
    test('a body refused without a session ends the session with the reason '
        'of a probe', () async {
      final probes = <String>[];
      final client = HttpRpcClient(
        endpoint: endpoint,
        tokenOf: () => 'baza-a.old',
        client: MockClient((req) async {
          final call = asJsonMap(jsonDecode(req.body));
          final method = call['method']! as String;
          if (method == 'cash.bankStatement.import') {
            return http.Response(
              jsonEncode({
                'jsonrpc': '2.0',
                'id': null,
                'error': {
                  'code': -32600,
                  'message': 'Запит без входу завеликий',
                  'data': {
                    'kind': 'BODY_TOO_LARGE_WITHOUT_SESSION',
                    'maxBytes': 12582912,
                  },
                },
              }),
              413,
              headers: {'content-type': 'application/json'},
            );
          }
          probes.add(method);
          return json({
            'jsonrpc': '2.0',
            'id': call['id'],
            'error': {
              'code': 1007,
              'message': 'Пароль змінено. Увійдіть з новим паролем',
              'data': {'kind': 'SESSION_ENDED', 'reason': 'PASSWORD_CHANGED'},
            },
          });
        }),
      );
      final lost = <AuthLost>[];
      final sub = client.authLost.listen(lost.add);
      await expectLater(
        client.call('cash.bankStatement.import', {'content': 'x'}),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', 1007)
              .having((e) => e.isSessionLost, 'lost', isTrue),
        ),
      );
      await Future<void>.delayed(Duration.zero);
      expect(probes, ['changes.since']);
      expect(lost, hasLength(1));
      await sub.cancel();
    });

    // The server also returns this rejection to a live session when its
    // database fails for a moment, so only the server's own statement that the
    // session is gone signs the user out: a probe without a response leaves the
    // rejection of the batch (the next poll reveals a real end).
    test('a probe without an answer keeps the session: the refusal of the '
        'batch stays', () async {
      final client = HttpRpcClient(
        endpoint: endpoint,
        tokenOf: () => 'baza-a.old',
        retryDelays: const [],
        client: MockClient((req) async {
          if (jsonDecode(req.body) is List) return json(tooLarge);
          throw http.ClientException('connection reset');
        }),
      );
      final lost = <AuthLost>[];
      final sub = client.authLost.listen(lost.add);
      await expectLater(
        client.batch(reports),
        throwsA(isA<RpcException>().having((e) => e.code, 'code', -32600)),
      );
      await Future<void>.delayed(Duration.zero);
      expect(lost, isEmpty);
      await sub.cancel();
    });

    test(
      'a live session and a large batch: answered as before, no probe',
      () async {
        var posts = 0;
        final client = HttpRpcClient(
          endpoint: endpoint,
          tokenOf: () => 'baza-a.live',
          client: MockClient((req) async {
            posts++;
            final sent = asJsonList(jsonDecode(req.body));
            return json([
              for (final r in sent)
                {'jsonrpc': '2.0', 'id': asJsonMap(r)['id'], 'result': 1},
            ]);
          }),
        );
        final lost = <AuthLost>[];
        final sub = client.authLost.listen(lost.add);
        final out = await client.batch(reports);
        expect(out.map((o) => o.value), everyElement(1));
        expect(posts, 1);
        expect(lost, isEmpty);
        await sub.cancel();
      },
    );

    test(
      'the same refusal without a token stays the refusal of the batch',
      () async {
        final client = HttpRpcClient(
          endpoint: endpoint,
          client: MockClient((req) async => json(tooLarge)),
        );
        await expectLater(
          client.batch(reports),
          throwsA(isA<RpcException>().having((e) => e.code, 'code', -32600)),
        );
      },
    );
  });

  group('RpcException', () {
    // Which 1007 ends the session.
    test('1007: the session is lost or the call is refused', () {
      RpcException of(String? kind) => RpcException.fromJson({
        'code': 1007,
        'message': 'x',
        'data': {'kind': ?kind},
      });
      for (final kind in [
        null,
        'NOT_LOGGED_IN',
        'SESSION_ENDED',
        'USER_DISABLED',
        'UNKNOWN_USER',
      ]) {
        expect(of(kind).isSessionLost, isTrue, reason: '$kind');
        expect(of(kind).isForbidden, isFalse, reason: '$kind');
      }
      for (final kind in ['FORBIDDEN', 'WRONG_BASE', 'A_NEW_KIND']) {
        expect(of(kind).isSessionLost, isFalse, reason: kind);
        expect(of(kind).isForbidden, isTrue, reason: kind);
      }
      const other = RpcException(code: 1004, message: 'Не знайдено');
      expect(other.isSessionLost, isFalse);
      expect(other.isForbidden, isFalse);
    });

    test('1009 gives the wait the server asks for', () {
      final e = RpcException.fromJson({
        'code': 1009,
        'message': '',
        'data': {'kind': 'UPGRADING', 'retryAfterMs': 250},
      });
      expect(e.isBusy, isTrue);
      expect(e.kind, 'UPGRADING');
      expect(e.retryAfter, const Duration(milliseconds: 250));
      expect(e.message, 'База зайнята іншою операцією. Спробуйте ще раз');
      expect(e.isLostInTransit, isFalse);
    });

    test('HTTP 500 is not lost in transit, 504 is', () {
      const e500 = RpcException(
        code: RpcErrorCode.badResponse,
        message: 'HTTP 500',
        httpStatus: 500,
      );
      const e504 = RpcException(
        code: RpcErrorCode.badResponse,
        message: 'HTTP 504',
        httpStatus: 504,
      );
      expect(e500.isLostInTransit, isFalse);
      expect(e504.isLostInTransit, isTrue);
    });

    test('non-map error payload', () {
      final e = RpcException.fromJson('boom');
      expect(e.code, RpcErrorCode.badResponse);
      expect(e.messages, isEmpty);
    });

    test('plain string messages are tolerated', () {
      final e = RpcException.fromJson({
        'code': 1006,
        'message': 'Порушено правило',
        'data': {
          'messages': ['Перше', null, 'Друге'],
        },
      });
      expect(e.messages.map((m) => m.message), ['Перше', 'Друге']);
      expect(e.messages.every((m) => m.field == null), isTrue);
    });
  });

  // A 1007 is reported with the token the call was sent with, not the one the
  // client holds when the response arrives (another database may have been
  // opened meanwhile): the client ends only the session the call belonged to.
  group('1007', () {
    http.Response answer1007(http.Request req, String kind) {
      final body = jsonDecode(req.body);
      JsonMap error(Object? id) => {
        'jsonrpc': '2.0',
        'id': id,
        'error': {
          'code': 1007,
          'message': 'Вхід не виконано. Увійдіть у базу',
          'data': {'kind': kind},
        },
      };
      if (body is List) {
        return json([for (final b in body) error(asJsonMap(b)['id'])]);
      }
      return json(error(asJsonMap(body)['id']));
    }

    http.Response notLoggedIn(http.Request req) =>
        answer1007(req, 'NOT_LOGGED_IN');

    // A rejected call is not a lost session; if it were, every rejection over
    // permissions would throw the user out.
    test(
      'FORBIDDEN and WRONG_BASE refuse the call, the session stays',
      () async {
        final client = HttpRpcClient(
          endpoint: endpoint,
          methodKinds: const RpcMethodKinds(),
          tokenOf: () => 'baza-a.secret',
          client: MockClient((req) async {
            final body = jsonDecode(req.body);
            final method = body is Map ? body['method'] : null;
            return answer1007(
              req,
              method == 'infobase.rename' ? 'WRONG_BASE' : 'FORBIDDEN',
            );
          }),
        );
        final lost = <AuthLost>[];
        final sub = client.authLost.listen(lost.add);
        addTearDown(sub.cancel);

        await expectLater(
          client.call('doc.post', {'id': 'd1'}),
          throwsA(
            isA<RpcException>().having((e) => e.isForbidden, 'forbidden', true),
          ),
        );
        await expectLater(
          client.call('infobase.rename', {'id': 'baza-b', 'name': 'Б'}),
          throwsA(
            isA<RpcException>().having((e) => e.isForbidden, 'forbidden', true),
          ),
        );
        final out = await client.batch(const [RpcRequest('doc.list')]);
        await Future<void>.delayed(Duration.zero);

        expect(out.single.error!.isForbidden, isTrue);
        expect(lost, isEmpty);
      },
    );

    test('a call reports the token it went with', () async {
      String? token = 'baza-a.secret';
      final sentWith = <String?>[];
      final gate = Completer<void>();
      final client = HttpRpcClient(
        endpoint: endpoint,
        methodKinds: const RpcMethodKinds(),
        tokenOf: () => token,
        client: MockClient((req) async {
          sentWith.add(req.headers['Authorization']);
          await gate.future;
          return notLoggedIn(req);
        }),
      );
      final lost = <AuthLost>[];
      final sub = client.authLost.listen(lost.add);
      addTearDown(sub.cancel);

      final call = client.call('catalog.list', {'type': 'organization'});
      await Future<void>.delayed(Duration.zero);
      token = 'baza-b.secret';
      gate.complete();
      await expectLater(call, throwsA(isA<RpcException>()));
      await Future<void>.delayed(Duration.zero);

      expect(sentWith, ['Bearer baza-a.secret']);
      expect(lost.single.token, 'baza-a.secret');
      expect(lost.single.kind, 'NOT_LOGGED_IN');
    });

    test('a call without a token reports none; a batch — its token', () async {
      String? token;
      final client = HttpRpcClient(
        endpoint: endpoint,
        methodKinds: const RpcMethodKinds(),
        tokenOf: () => token,
        client: MockClient((req) async => notLoggedIn(req)),
      );
      final lost = <AuthLost>[];
      final sub = client.authLost.listen(lost.add);
      addTearDown(sub.cancel);

      await expectLater(
        client.call('changes.since', {}),
        throwsA(isA<RpcException>()),
      );
      token = 'baza-b.secret';
      await client.batch(const [RpcRequest('doc.list')]);
      await Future<void>.delayed(Duration.zero);

      expect([for (final l in lost) l.token], [null, 'baza-b.secret']);
    });
  });
}
