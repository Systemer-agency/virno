// What the helper reads for an answer: the help as the person, the base with a
// token that only reads, and nothing of the base without the consent.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/helper/helper_api.dart';
import 'package:oblik/features/helper/helper_tools.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures_helper.dart';

HelperCall _call(String tool, Map<String, Object?>? arguments) =>
    HelperCall(id: 'call-0', tool: tool, arguments: arguments);

final _read = _call('read', {
  'method': 'report.run',
  'params': {'code': 'trial_balance'},
  'step': 'сальдо рахунку 361',
});

void main() {
  late HelperServer server;
  late DateTime now;
  late HelperTools tools;

  /// What the tool `draft` got.
  late List<JsonMap> drafted;

  Future<String> run(HelperCall call, {required bool data}) => tools.run(
    call,
    data: data,
    draft: (arguments) async {
      drafted.add(arguments);
      return {'shown': true};
    },
  );

  setUp(() {
    server = HelperServer(FakeRpc());
    server.rpc.onValue('report.run', {
      'rows': [
        {'account': '361', 'balance': '96000.00'},
      ],
    });
    now = DateTime(2026, 3, 20, 12);
    tools = HelperTools(server.transport, now: () => now);
    drafted = [];
  });

  test(
    'the base is read with a token that only reads, one for all calls',
    () async {
      final result = await run(_read, data: true);
      expect(jsonDecode(result), {
        'rows': [
          {'account': '361', 'balance': '96000.00'},
        ],
      });
      await run(_read, data: true);
      expect(server.read, [('read-1', 'report.run'), ('read-1', 'report.run')]);
      final asked = server.rpc.paramsOf('session.agentToken.create').single;
      expect(asked['access'], 'READ');
      expect(asked['ttlSeconds'], 600);
    },
  );

  test('a token near its end is replaced before the call', () async {
    await run(_read, data: true);
    now = now.add(const Duration(minutes: 9, seconds: 1));
    await run(_read, data: true);
    expect([for (final (token, _) in server.read) token], ['read-1', 'read-2']);
  });

  test(
    'a token the server forgot is replaced and the call repeated once',
    () async {
      await run(_read, data: true);
      server.forgotten.add('read-1');
      expect(await run(_read, data: true), contains('96000.00'));
      expect(
        [for (final (token, _) in server.read) token],
        ['read-1', 'read-1', 'read-2'],
      );
      // The second refusal is told to the model, not repeated for ever.
      server.forgotten.addAll(['read-2', 'read-3']);
      expect(await run(_read, data: true), contains('"error"'));
      expect(server.read, hasLength(5));
    },
  );

  test('without the consent nothing of the base is read, even if the model '
      'asks', () async {
    final result = await run(_read, data: false);
    expect(jsonDecode(result), HelperTools.notAllowed);
    expect(server.read, isEmpty);
    expect(server.rpc.count('session.agentToken.create'), 0);
    // What the program can do is no data of the base.
    server.rpc.onValue('api.search', {'hits': <Object?>[]});
    await run(
      _call('read', {'method': 'api.search', 'params': <String, Object?>{}}),
      data: false,
    );
    expect(server.read, [('read-1', 'api.search')]);
  });

  test('a document is filled in only with the consent to the data', () async {
    final call = _call('draft', {'type': 'cash.receipt'});
    expect(jsonDecode(await run(call, data: true)), {'shown': true});
    expect(drafted.single, {'type': 'cash.receipt'});
    expect(jsonDecode(await run(call, data: false)), HelperTools.notAllowed);
    expect(drafted, hasLength(1));
    expect(HelperTools.stepOf(call), 'Заповнюю форму документа');
    expect(HelperTools.sourceOf(call), isNull);
  });

  test('the help is read as the person, without a token', () async {
    server.rpc
      ..onValue('help.search', {'hits': <Object?>[]})
      ..onValue('help.page.get', {'text': '# Каса'});
    await run(_call('help_search', {'query': 'каса'}), data: false);
    final page = await run(
      _call('help_page', {'id': 'cash', 'anchor': 'pko'}),
      data: false,
    );
    expect(page, contains('# Каса'));
    expect(server.rpc.lastParams('help.search')['query'], 'каса');
    expect(server.rpc.lastParams('help.page.get'), {
      'id': 'cash',
      'anchor': 'pko',
    });
    expect(server.read, isEmpty);
  });

  test('a refusal of the server is an answer for the model', () async {
    server.rpc.onError(
      'report.run',
      const RpcException(
        code: RpcErrorCode.validation,
        message: 'Немає параметра «from»',
        data: {'kind': 'VALIDATION'},
      ),
    );
    final result = jsonDecode(await run(_read, data: true)) as Map;
    expect((result['error'] as Map)['message'], 'Немає параметра «from»');
  });

  test('a call the client cannot run is told to the model', () async {
    expect(
      await run(_call('read', null), data: true),
      contains('не JSON-об\'єкт'),
    );
    expect(
      await run(_call('read', {'params': <String, Object?>{}}), data: true),
      contains('method'),
    );
    expect(
      await run(_call('write', {'method': 'doc.save'}), data: true),
      contains('Інструмента «write» немає'),
    );
    expect(server.read, isEmpty);
  });

  test('a long result is cut and says so', () async {
    server.rpc.onValue('report.run', {'text': '😀' * 20000});
    final result = await run(_read, data: true);
    expect(result.length, lessThan(HelperTools.longestResult + 200));
    expect(result, contains('обрізано'));
    // No half of a character: the result is valid text.
    expect(utf8.decode(utf8.encode(result)), result);
  });

  test('what the person sees while it reads', () {
    expect(HelperTools.stepOf(_read), 'Дивлюся: сальдо рахунку 361');
    expect(
      HelperTools.stepOf(_call('help_search', {'query': 'каса'})),
      'Шукаю в довідці: каса',
    );
    expect(HelperTools.stepOf(_call('help_page', {})), 'Читаю довідку');
    expect(HelperTools.stepOf(_call('read', null)), 'Дивлюся в програмі');
  });

  test('what an answer says it read', () {
    expect(HelperTools.sourceOf(_read), 'сальдо рахунку 361');
    expect(HelperTools.sourceOf(_call('help_search', {})), 'довідка');
    expect(HelperTools.sourceOf(_call('help_page', {})), 'довідка');
    expect(
      HelperTools.sourceOf(
        _call('read', {'method': 'api.guide', 'step': 'як дивитися борги'}),
      ),
      'опис програми',
    );
    expect(HelperTools.sourceOf(_call('read', null)), 'дані програми');
  });
}
