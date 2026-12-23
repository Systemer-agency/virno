// What the client remembers for a bug report:
// the ring buffers, the copies of RPC parameters without secrets, the errors,
// the page context, and the calls the HTTP client records.
import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/diagnostics/diagnostics_store.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

http.Response _json(Object body) => http.Response.bytes(
  utf8.encode(jsonEncode(body)),
  200,
  headers: {'content-type': 'application/json; charset=utf-8'},
);

void main() {
  test('a ring buffer keeps the last items, oldest first', () {
    final b = RingBuffer<int>(3);
    for (var i = 1; i <= 5; i++) {
      b.add(i);
    }
    expect(b.toList(), [3, 4, 5]);
    expect(b.last, 5);
    expect(b.length, 3);
  });

  test('the polling does not push the calls of the accountant out of the '
      'log; its failures are kept', () {
    final d = ClientDiagnostics();
    final at = DateTime(2026, 3, 20);
    const ms = Duration(milliseconds: 5);
    d.recordCall(
      method: 'doc.save',
      params: {'n': 1},
      startedAt: at,
      duration: ms,
    );
    for (var i = 0; i < 100; i++) {
      d.recordCall(
        method: 'changes.since',
        params: {'cursor': i},
        startedAt: at,
        duration: ms,
      );
      if (i % 10 == 0) {
        d.recordCall(
          method: 'presence.set',
          params: {'mode': 'view'},
          startedAt: at,
          duration: ms,
        );
      }
    }
    d.recordCall(
      method: 'changes.since',
      params: {'cursor': 100},
      startedAt: at,
      duration: ms,
      errorMessage: 'Немає з\'єднання з сервером',
    );
    d.recordCall(
      method: 'presence.set',
      params: {'mode': 'view'},
      startedAt: at,
      duration: ms,
      errorCode: 1007,
      errorMessage: 'Сеанс завершено',
    );
    d.recordCall(
      method: 'doc.save',
      params: {'n': 2},
      startedAt: at,
      duration: ms,
    );
    expect(d.rpcCalls.toList().map((c) => c.method), [
      'doc.save',
      'changes.since',
      'presence.set',
      'doc.save',
    ]);
    expect(d.rpcCalls.toList()[2].errorCode, 1007);
  });

  test('the call log keeps 50 calls', () {
    final d = ClientDiagnostics();
    for (var i = 0; i < 60; i++) {
      d.recordCall(
        method: 'doc.get',
        params: {'i': i},
        startedAt: DateTime(2026, 3, 20),
        duration: const Duration(milliseconds: 5),
      );
    }
    final calls = d.rpcCalls.toList();
    expect(calls, hasLength(50));
    expect(calls.first.params, {'i': 10});
    expect(calls.last.toJson(), {
      'method': 'doc.get',
      'params': {'i': 59},
      'startedAt': DateTime(2026, 3, 20).toUtc().toIso8601String(),
      'durationMs': 5,
    });
  });

  test('parameters are copied without passwords and very long strings', () {
    final original = {
      'baseId': 'b1',
      'password': 'secret1',
      'currentPassword': 'old',
      'token': 'b1.abc',
      'firstUser': {'name': 'Анна', 'password': 'x'},
      'files': [
        {'content': 'a' * 5000},
      ],
    };
    final copy = sanitizeParams(original)! as Map<String, Object?>;
    expect(copy['baseId'], 'b1');
    expect(copy['password'], '***');
    expect(copy['currentPassword'], '***');
    expect(copy['token'], '***');
    expect((copy['firstUser']! as Map)['password'], '***');
    final content =
        ((copy['files']! as List).first as Map)['content'] as String;
    expect(content.length, lessThan(maxParamString + 40));
    expect(content, endsWith('(5000 символів)'));
    // the original is untouched
    expect(original['password'], 'secret1');
    // A report itself is not logged: its screenshot is megabytes.
    final d = ClientDiagnostics()
      ..recordCall(
        method: 'bug.report',
        params: {'screenshot': 'x'},
        startedAt: DateTime.now(),
        duration: Duration.zero,
      );
    expect(d.rpcCalls.length, 0);
  });

  test('the calls with the own GitHub tokens are not logged at all', () {
    final d = ClientDiagnostics();
    for (final m in ['bug.token.set', 'bug.token.check']) {
      d.recordCall(
        method: m,
        params: {'issuesToken': 'ghp_never', 'filesToken': 'ghp_never'},
        startedAt: DateTime.now(),
        duration: Duration.zero,
      );
    }
    expect(d.rpcCalls.length, 0);
    // A call with a token under another name is masked.
    d.recordCall(
      method: 'other.call',
      params: {'issuesToken': 'ghp_never'},
      startedAt: DateTime.now(),
      duration: Duration.zero,
    );
    expect(
      jsonEncode([for (final c in d.rpcCalls.toList()) c.toJson()]),
      isNot(contains('ghp_never')),
    );
  });

  test('an error repeated right after itself is counted once', () {
    final d = ClientDiagnostics()
      ..recordError('banner', 'Не заповнено поле «Контрагент»')
      ..recordError('banner', 'Не заповнено поле «Контрагент»')
      ..recordError('snack', 'Період закрито')
      ..recordError('banner', '   ');
    final errors = d.errors.toList();
    expect(errors, hasLength(2));
    expect(errors.first.toJson()['count'], 2);
    expect(errors.last.toJson()['kind'], 'snack');
  });

  test('the top-most page tells its context', () {
    final d = ClientDiagnostics();
    final doc = Object();
    final card = Object();
    d.setPage(
      doc,
      () => const PageContext(kind: 'document', title: 'Реалізація'),
    );
    expect(d.currentPage()!.kind, 'document');
    d.setPage(card, () => const PageContext(kind: 'catalogItem'));
    expect(d.currentPage()!.kind, 'catalogItem');
    d.removePage(card);
    expect(d.currentPage()!.title, 'Реалізація');
    d.setPage(card, () => null);
    expect(d.currentPage()!.kind, 'document', reason: 'nothing to tell yet');
  });

  test('the HTTP client records calls, batches and errors', () async {
    final d = ClientDiagnostics();
    final sentIds = <String, String>{};
    final client = HttpRpcClient(
      endpoint: Uri.parse('http://127.0.0.1:9/rpc'),
      diagnostics: d,
      client: MockClient((request) async {
        final body = jsonDecode(request.body);
        for (final r in body is List<Object?> ? body : [body]) {
          final m = r! as Map<String, Object?>;
          final params = m['params']! as Map<String, Object?>;
          sentIds['${m['method']}:${params['id'] ?? ''}'] =
              params['requestId']! as String;
        }
        if (body is List<Object?>) {
          final ids = [
            for (final r in body) (r! as Map<String, Object?>)['id'],
          ];
          return _json([
            {'jsonrpc': '2.0', 'id': ids[0], 'result': 1},
            {
              'jsonrpc': '2.0',
              'id': ids[1],
              'error': {'code': 1004, 'message': 'Не знайдено'},
            },
          ]);
        }
        final map = body as Map<String, Object?>;
        if (map['method'] == 'doc.save') {
          return _json({
            'jsonrpc': '2.0',
            'id': map['id'],
            'error': {
              'code': 1001,
              'message': 'Не заповнено поле «Контрагент»',
            },
          });
        }
        return _json({
          'jsonrpc': '2.0',
          'id': map['id'],
          'result': <String, Object?>{},
        });
      }),
    );
    await client.call('system.info.get');
    await expectLater(
      client.call('doc.save', {
        'doc': {'type': 'sale'},
      }),
      throwsA(isA<RpcException>()),
    );
    await client.batch(const [
      RpcRequest('doc.get', {'id': 'a'}),
      RpcRequest('doc.get', {'id': 'b'}),
    ]);
    final calls = [for (final c in d.rpcCalls.toList()) c.toJson()];
    expect(
      [for (final c in calls) c['method']],
      ['system.info.get', 'doc.save', 'doc.get', 'doc.get'],
    );
    expect(calls[1]['error'], {
      'code': 1001,
      'message': 'Не заповнено поле «Контрагент»',
    });
    expect(calls[1]['params'], {
      'doc': {'type': 'sale'},
    });
    expect(calls[2]['batch'], true);
    expect(calls[2].containsKey('error'), isFalse);
    expect((calls[3]['error']! as Map)['code'], 1004);
    // Each line names the `requestId` the call was sent with: the same value is
    // in the journal of changes and in the server's request log.
    expect(calls[0]['requestId'], sentIds['system.info.get:']);
    expect(calls[1]['requestId'], sentIds['doc.save:']);
    expect(calls[2]['requestId'], sentIds['doc.get:a']);
    expect(calls[3]['requestId'], sentIds['doc.get:b']);
    expect(calls[2]['requestId'], isNot(calls[3]['requestId']));
    // The caller's params stay unchanged.
    expect(calls[2]['params'], {'id': 'a'});
    expect(calls.where((c) => c.containsKey('background')), isEmpty);
  });

  test('the HTTP client does not record the answer to a call or a batch of '
      'a session that has ended while it was on its way', () async {
    final d = ClientDiagnostics();
    final answer = Completer<void>();
    final client = HttpRpcClient(
      endpoint: Uri.parse('http://127.0.0.1:9/rpc'),
      diagnostics: d,
      client: MockClient((request) async {
        await answer.future;
        final body = jsonDecode(request.body);
        final error = {'code': 1007, 'message': 'Вхід не виконано'};
        if (body is List<Object?>) {
          return _json([
            for (final r in body)
              {
                'jsonrpc': '2.0',
                'id': (r! as Map<String, Object?>)['id'],
                'error': error,
              },
          ]);
        }
        final map = body as Map<String, Object?>;
        return _json({'jsonrpc': '2.0', 'id': map['id'], 'error': error});
      }),
    );
    final call = client
        .call('doc.list')
        .then<Object?>(
          (v) => v,
          onError: (_) {
            return null;
          },
        );
    final batch = client.batch(const [
      RpcRequest('doc.get', {'id': 'a'}),
      RpcRequest('doc.get', {'id': 'b'}),
    ]);
    d.newSession();
    answer.complete();
    await call;
    await batch;
    expect(d.rpcCalls.length, 0);
    // A call of the new session is recorded as usual.
    await expectLater(client.call('doc.list'), throwsA(isA<RpcException>()));
    expect(d.rpcCalls.length, 1);
  });

  test('a call made without the person is logged with its mark', () async {
    final d = ClientDiagnostics();
    final client = HttpRpcClient(
      endpoint: Uri.parse('http://127.0.0.1:9/rpc'),
      diagnostics: d,
      backgroundOf: () => true,
      client: MockClient((request) async {
        final map = jsonDecode(request.body) as Map<String, Object?>;
        return _json({
          'jsonrpc': '2.0',
          'id': map['id'],
          'result': <Object?>[],
        });
      }),
    );
    await client.call('session.list', {'requestId': 'own-1'});
    final c = d.rpcCalls.last!.toJson();
    expect(c['requestId'], 'own-1');
    expect(c['background'], true);
    expect(c['params'], {'requestId': 'own-1'});
  });

  test('a lost server is recorded as an error of the call', () async {
    final d = ClientDiagnostics();
    final client = HttpRpcClient(
      endpoint: Uri.parse('http://127.0.0.1:9/rpc'),
      diagnostics: d,
      client: MockClient((_) async => throw http.ClientException('refused')),
    );
    await expectLater(client.call('doc.list'), throwsA(isA<RpcException>()));
    final c = d.rpcCalls.last!.toJson();
    expect(c['method'], 'doc.list');
    expect((c['error']! as Map)['code'], RpcErrorCode.network);
  });

  test('the HTTP client keeps the kind and the messages of the fields of a refusal (the screen context of the modules)', () async {
    final d = ClientDiagnostics();
    final client = HttpRpcClient(
      endpoint: Uri.parse('http://127.0.0.1:9/rpc'),
      diagnostics: d,
      client: MockClient((request) async {
        final map = jsonDecode(request.body) as Map<String, Object?>;
        return _json({
          'jsonrpc': '2.0',
          'id': map['id'],
          'error': {
            'code': 1001,
            'message': 'Перевірте заповнення полів',
            'data': {
              'kind': 'VALIDATION',
              'messages': [
                {'field': 'goods[2].qty', 'message': 'Кількість більше 0'},
              ],
            },
          },
        });
      }),
    );
    await expectLater(client.call('doc.save'), throwsA(isA<RpcException>()));
    final call = d.rpcCalls.last!;
    expect(call.errorKind, 'VALIDATION');
    expect(call.errorFields.single.field, 'goods[2].qty');
    expect(call.toJson()['error'], {
      'code': 1001,
      'message': 'Перевірте заповнення полів',
      'kind': 'VALIDATION',
      'messages': [
        {'field': 'goods[2].qty', 'message': 'Кількість більше 0'},
      ],
    });
  });

  test('changes: a page that comes, changes or goes, and a failed call; '
      'not a successful call, nor a page that is not there', () {
    final d = ClientDiagnostics();
    var heard = 0;
    d.changes.addListener(() => heard++);
    final page = Object();
    d.setPage(page, () => null);
    expect(heard, 1);
    d.pageChanged(page);
    expect(heard, 2);
    d.pageChanged(Object());
    expect(heard, 2, reason: 'not a page of the screen');
    final at = DateTime(2026, 12, 2);
    d.recordCall(
      method: 'doc.get',
      params: null,
      startedAt: at,
      duration: Duration.zero,
    );
    expect(heard, 2);
    d.recordCall(
      method: 'doc.post',
      params: null,
      startedAt: at,
      duration: Duration.zero,
      errorCode: 1002,
      errorMessage: 'Немає залишку',
    );
    expect(heard, 3);
    d.removePage(page);
    expect(heard, 4);
    d.removePage(page);
    expect(heard, 4, reason: 'already gone');
  });

  test('a call is running until its answer comes: a bug report sees what '
      'still waits', () async {
    final d = ClientDiagnostics();
    final answer = Completer<void>();
    final client = HttpRpcClient(
      endpoint: Uri.parse('http://127.0.0.1:9/rpc'),
      diagnostics: d,
      client: MockClient((request) async {
        await answer.future;
        final m = jsonDecode(request.body) as Map<String, Object?>;
        return _json({
          'jsonrpc': '2.0',
          'id': m['id'],
          'result': <String, Object?>{},
        });
      }),
    );
    final call = client.call('doc.get', {'id': 'd-1'});
    await Future<void>.delayed(Duration.zero);
    expect([for (final c in d.pendingCalls()) c.method], ['doc.get']);
    final json = d.pendingCalls().single.toJson(DateTime.now());
    expect(json['runningMs'], isA<int>());
    expect(json['requestId'], isA<String>());
    answer.complete();
    await call;
    expect(d.pendingCalls(), isEmpty);
    expect(d.rpcCalls.last?.method, 'doc.get');
    // The polling is not «running».
    d.callStarted(method: 'changes.since');
    expect(d.pendingCalls(), isEmpty);
  });

  test('the calls and those still running outlive a reload of the page', () {
    final store = _MemoryStore();
    final before = ClientDiagnostics()..attachStore(store);
    before
      ..recordCall(
        method: 'doc.list',
        params: {'type': 'vat.incoming_tax_invoice'},
        startedAt: DateTime(2026, 12, 6, 11, 8, 48),
        duration: const Duration(milliseconds: 7),
      )
      ..callStarted(method: 'doc.get', requestId: 'r-9');
    // The page goes away (F5): `pagehide`.
    store.leave();
    final after = ClientDiagnostics()..attachStore(store);
    final left = after.previousPage!;
    expect(
      [for (final c in left['rpcCalls']! as List) (c as Map)['method']],
      ['doc.list'],
    );
    final pending = (left['pendingCalls']! as List).single as Map;
    expect(pending['method'], 'doc.get');
    expect(pending['requestId'], 'r-9');
    // This page starts with its own calls.
    expect(after.rpcCalls.length, 0);
    expect(after.pendingCalls(), isEmpty);
    // Another user: nothing from the previous page is reported.
    after.newSession();
    expect(after.previousPage, isNull);
  });

  test('the load of the page: the navigation timing to the first frame', () {
    final d = ClientDiagnostics()
      ..noteFirstFrame({
        'navigation': 'reload',
        'responseEndMs': 120,
        'nowMs': 2400,
      });
    expect(d.loadTiming, {
      'navigation': 'reload',
      'responseEndMs': 120,
      'firstFrameMs': 2400,
    });
    // Outside a browser nothing is known.
    final desktop = ClientDiagnostics()..noteFirstFrame(null);
    expect(desktop.loadTiming, isNull);
  });
}

/// An in-memory `sessionStorage` of a tab: [read] gives back to the next page
/// what [write] keeps; [leave] means the page goes away.
class _MemoryStore implements DiagnosticsStore {
  String? _text;
  final _flush = <void Function()>[];

  @override
  String? read() => _text;

  @override
  void write(String text) => _text = text;

  @override
  void onLeave(void Function() flush) => _flush.add(flush);

  void leave() {
    for (final f in _flush) {
      f();
    }
  }
}
