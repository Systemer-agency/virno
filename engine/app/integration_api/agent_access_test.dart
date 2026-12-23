// Agent tokens through the app's own clients against a live ledgerd. A user
// logs in and issues a token to herself («Система» issues none). The client
// models of `user.agentToken.*` read the server's JSON, and a client with the
// agent token in `Authorization: Bearer` acts on her behalf with the access of
// the token: with READ it can read (employees too, because personal data has no
// separate areas), and it gets 1007 FORBIDDEN for writing and administration,
// 1001 UNKNOWN_FIELD for a misspelled parameter and 1007 SESSION_ENDED once the
// token is revoked. A write made with a WRITE token is journaled as the user's,
// marked AGENT.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/auth/auth_api.dart';
import 'package:oblik/features/users/agent_tokens_api.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  /// A client of the same server that sends [token].
  HttpRpcClient agentClient(String token) => HttpRpcClient(
    endpoint: ServerConfig.rpcUri(server!.base),
    client: http.Client(),
    tokenOf: () => token,
  );

  /// A new user of `ledgerd serve` (database `local`), logged in: a client with
  /// her session token, and her id.
  Future<(HttpRpcClient, String)> person(String name) async {
    final created = await AuthApi(server!.rpc).userCreate(
      name: name,
      password: LiveServer.password,
      roles: ['administrator'],
    );
    final session = await AuthApi(
      server.rpc,
    ).login(baseId: 'local', userId: created.id, password: LiveServer.password);
    return (agentClient(session.token), created.id);
  }

  Future<RpcException> refused(Future<Object?> call) async {
    try {
      await call;
    } on RpcException catch (e) {
      return e;
    }
    fail('the call was expected to fail');
  }

  group('agent tokens', () {
    test('a READ token of a person reads what she reads, and nothing '
        'else', () async {
      final suffix = LiveServer.uniqueSuffix();
      // Nobody without a login issues a token (the login is required: a tool of
      // the release logs in).
      final nobody = await refused(
        AgentTokensApi(server!.anonymous)
            .create(label: 'без входу', access: TokenAccess.read),
      );
      expect(nobody.code, 1007);

      final (anna, annaId) = await person('Анна $suffix');
      final tokens = AgentTokensApi(anna);
      final issued = await tokens.create(
        label: 'API-тест $suffix',
        access: TokenAccess.read,
      );
      // `ledgerd serve` has one database, `local`.
      expect(issued.token, startsWith('local.agt_'));
      expect(issued.info.userId, annaId);
      expect(issued.info.userName, 'Анна $suffix');
      expect(issued.info.access, TokenAccess.read);
      expect(
        issued.info.tokenHint,
        issued.token.substring(issued.token.length - 4),
      );

      final listed = await tokens.list();
      final mine = listed.singleWhere((t) => t.id == issued.info.id);
      expect(mine.active, isTrue);
      expect(mine.label, 'API-тест $suffix');
      expect(mine.userName, 'Анна $suffix');

      final agent = agentClient(issued.token);
      final api = LedgerApi(agent);
      final org = await server.orgId();
      final counterparties = await api.catalogList(type: 'counterparty');
      expect(counterparties.total, greaterThan(0));

      final write = await refused(
        agent.call('catalog.save', {
          'type': 'counterparty',
          'item': {'name': 'ТОВ «Агентська» $suffix'},
        }),
      );
      expect(write.code, 1007);
      expect((write.data as Map)['kind'], 'FORBIDDEN');
      expect((write.data as Map)['reason'], 'READ_ONLY');

      final admin = await refused(
        agent.call('user.create', {
          'name': 'Ще користувач $suffix',
          'password': LiveServer.password,
        }),
      );
      expect((admin.data as Map)['reason'], 'ADMIN');

      // The employees with their salaries: no area of personal data.
      final staff = await agent.call('payroll.employee.list', {'org': org});
      expect(staff, isA<List<Object?>>());

      final typo = await refused(
        agent.call('catalog.list', {'type': 'counterparty', 'serch': 'ТОВ'}),
      );
      expect(typo.code, 1001);
      expect(typo.messages.single.field, 'serch');

      final revoked = await tokens.revoke(issued.info.id);
      expect(revoked.revoked, isTrue);
      expect(revoked.active, isFalse);
      final ended = await refused(
        agent.call('catalog.list', {'type': 'counterparty'}),
      );
      expect(ended.code, 1007);
      expect((ended.data as Map)['kind'], 'SESSION_ENDED');
    });

    test(
      'a WRITE token writes once per requestId; dryRun keeps nothing',
      () async {
        final suffix = LiveServer.uniqueSuffix();
        final (anna, annaId) = await person('Анна-запис $suffix');
        final issued = await AgentTokensApi(anna)
            .create(label: '', access: TokenAccess.write);
        final agent = agentClient(issued.token);
        final params = {
          'type': 'counterparty',
          'requestId': 'api-test-$suffix',
          'item': {
            'name': 'ТОВ «Агент $suffix»',
            'data': {'kind': 'LEGAL'},
          },
        };
        final first = await agent.call('catalog.save', params) as Map;
        final again = await agent.call('catalog.save', params) as Map;
        expect(again['id'], first['id']);

        final dry = await agent.call('catalog.save', {
          'type': 'counterparty',
          'dryRun': true,
          'item': {
            'name': 'ТОВ «Пробний $suffix»',
            'data': {'kind': 'LEGAL'},
          },
        }) as Map;
        expect(dry['dryRun'], isTrue);
        expect((dry['result'] as Map)['name'], 'ТОВ «Пробний $suffix»');
        final found = await LedgerApi(server!.rpc)
            .catalogList(type: 'counterparty', search: 'Пробний $suffix');
        expect(found.total, 0);

        final ops = await server.callMap('audit.operation.list', {
          'actorKind': 'AGENT',
          'search': 'Агент $suffix',
        });
        final items = ops['items']! as List;
        expect(items, hasLength(1));
        final op = items.single as Map;
        // On Анна's behalf, marked «через ШІ-агента».
        expect((op['user'] as Map)['kind'], 'AGENT');
        expect((op['user'] as Map)['id'], annaId);
        expect((op['user'] as Map)['name'], 'Анна-запис $suffix');
        expect(op['requestId'], 'api-test-$suffix');
      },
    );
  }, skip: skip);
}
