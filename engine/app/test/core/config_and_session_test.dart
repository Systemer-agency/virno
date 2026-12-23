import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/session_epoch.dart';
import 'package:oblik/core/storage/key_value_store.dart';

import '../support/fake_rpc.dart';
import '../support/fixtures.dart';

void main() {
  group('ServerConfig', () {
    test('validate', () {
      expect(ServerConfig.validate('http://127.0.0.1:8080'), isNull);
      expect(ServerConfig.validate('https://ledger.example.com/api/'), isNull);
      expect(ServerConfig.validate(''), isNotNull);
      expect(ServerConfig.validate('127.0.0.1:8080'), isNotNull);
      expect(ServerConfig.validate('ftp://host'), contains('http'));
      expect(ServerConfig.validate('http://host?x=1'), isNotNull);
    });

    test('endpoints derive from the base URL', () {
      final base = ServerConfig.tryParse('http://127.0.0.1:8080/')!;
      expect(base.toString(), 'http://127.0.0.1:8080');
      expect(ServerConfig.rpcUri(base).toString(), 'http://127.0.0.1:8080/rpc');
      expect(
        ServerConfig.healthUri(base).toString(),
        'http://127.0.0.1:8080/health',
      );
      final tls = ServerConfig.tryParse('https://example.com/ledger//')!;
      expect(
        ServerConfig.rpcUri(tls).toString(),
        'https://example.com/ledger/rpc',
      );
    });

    test('default without --dart-define', () {
      expect(ServerConfig.initial.toString(), ServerConfig.defaultUrl);
    });
  });

  group('serverUrlProvider', () {
    test('reads, persists and resets the URL', () async {
      final store = MemoryKeyValueStore({
        StoreKeys.serverUrl: 'http://10.0.0.5:9000',
      });
      final c = ProviderContainer.test(
        overrides: [keyValueStoreProvider.overrideWithValue(store)],
      );
      expect(c.read(serverUrlProvider).toString(), 'http://10.0.0.5:9000');
      final rpc = c.read(rpcProvider) as HttpRpcClient;
      expect(rpc.endpoint.toString(), 'http://10.0.0.5:9000/rpc');

      expect(
        await c.read(serverUrlProvider.notifier).set('not a url'),
        isNotNull,
      );
      expect(c.read(serverUrlProvider).toString(), 'http://10.0.0.5:9000');

      expect(
        await c.read(serverUrlProvider.notifier).set('http://192.0.2.1:8080/'),
        isNull,
      );
      expect(store.getString(StoreKeys.serverUrl), 'http://192.0.2.1:8080');
      expect(
        (c.read(rpcProvider) as HttpRpcClient).endpoint.toString(),
        'http://192.0.2.1:8080/rpc',
      );

      await c.read(serverUrlProvider.notifier).reset();
      expect(store.getString(StoreKeys.serverUrl), isNull);
      expect(c.read(serverUrlProvider).toString(), ServerConfig.defaultUrl);
    });

    test('another server gets no session token of the first one', () async {
      final c = ProviderContainer.test(
        overrides: [
          keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
        ],
      );
      c.read(sessionTokenProvider).value = 'base-1.secret';
      expect(c.read(sessionBaseProvider), 'base-1');
      await c.read(serverUrlProvider.notifier).set('http://192.0.2.1:8080/');
      expect(c.read(sessionTokenProvider).value, isNull);
      expect(c.read(sessionBaseProvider), '');
    });

    test('corrupted saved value falls back to default', () {
      final store = MemoryKeyValueStore({StoreKeys.serverUrl: '::::'});
      final c = ProviderContainer.test(
        overrides: [keyValueStoreProvider.overrideWithValue(store)],
      );
      expect(c.read(serverUrlProvider).toString(), ServerConfig.defaultUrl);
    });
  });

  group('session', () {
    ProviderContainer container(FakeRpc rpc, MemoryKeyValueStore store) =>
        ProviderContainer.test(
          retry: (_, _) => null,
          overrides: [
            rpcProvider.overrideWithValue(rpc),
            keyValueStoreProvider.overrideWithValue(store),
          ],
        );

    test('active organization falls back to the first one', () async {
      final c = container(standardRpc(), MemoryKeyValueStore());
      final org = await c.read(activeOrganizationFutureProvider);
      expect(org!.id, orgId);
    });

    test('stored organization is used and selection persists', () async {
      final store = MemoryKeyValueStore({StoreKeys.organization: org2Id});
      final c = container(standardRpc(), store);
      expect((await c.read(activeOrganizationFutureProvider))!.id, org2Id);
      await c.read(selectedOrganizationIdProvider.notifier).select(orgId);
      expect(store.getString(StoreKeys.organization), orgId);
      expect(
        (await c.read(activeOrganizationFutureProvider))!.name,
        'ТОВ «Приклад Трейд»',
      );
    });

    test('stale stored organization falls back', () async {
      final c = container(
        standardRpc(),
        MemoryKeyValueStore({StoreKeys.organization: 'gone'}),
      );
      expect((await c.read(activeOrganizationFutureProvider))!.id, orgId);
    });

    test('no organizations → null', () async {
      final rpc = standardRpc()..onValue('catalog.list', page(const []));
      final c = container(rpc, MemoryKeyValueStore());
      expect(await c.read(activeOrganizationFutureProvider), isNull);
    });

    test('working period defaults to current month and persists', () async {
      WorkingPeriodNotifier.now = () => DateTime(2026, 10, 29);
      addTearDown(() => WorkingPeriodNotifier.now = DateTime.now);
      final store = MemoryKeyValueStore();
      final c = container(standardRpc(), store);
      expect(c.read(workingPeriodProvider), Period(2026, 10));
      await c.read(workingPeriodProvider.notifier).next();
      expect(c.read(workingPeriodProvider), Period(2026, 11));
      expect(store.getString(StoreKeys.period), '2026-11');
      await c.read(workingPeriodProvider.notifier).set(Period(2025, 1));
      await c.read(workingPeriodProvider.notifier).previous();
      expect(store.getString(StoreKeys.period), '2024-12');

      final c2 = container(standardRpc(), store);
      expect(c2.read(workingPeriodProvider), Period(2024, 12));
    });

    // The period stored in the database arrives after the month of an address
    // (after the first frame, after a login).
    test('a period chosen in the session wins over the stored one; another '
        'session restores the stored one', () async {
      final c = container(standardRpc(), MemoryKeyValueStore());
      final period = c.read(workingPeriodProvider.notifier);
      await period.restore(Period(2026, 10));
      expect(c.read(workingPeriodProvider), Period(2026, 10));
      await period.set(Period(2026, 12));
      await period.restore(Period(2026, 11));
      expect(c.read(workingPeriodProvider), Period(2026, 12));

      c.read(sessionEpochProvider.notifier).next();
      await period.restore(Period(2026, 11));
      expect(c.read(workingPeriodProvider), Period(2026, 11));
    });

    test('metadata providers parse server answers', () async {
      final c = container(standardRpc(), MemoryKeyValueStore());
      expect((await c.read(documentTypesProvider.future)).map((t) => t.code), [
        'trade.sales_invoice',
        'cash.bank_receipt',
      ]);
      expect(
        (await c.read(catalogTypeProvider('item').future))!.hierarchical,
        isTrue,
      );
      expect(await c.read(catalogTypeProvider('nope').future), isNull);
      expect(
        (await c.read(reportMetaProvider('account_card').future))!.params,
        hasLength(4),
      );
      expect((await c.read(systemInfoProvider.future)).today, '2026-03-20');
    });
  });
}
