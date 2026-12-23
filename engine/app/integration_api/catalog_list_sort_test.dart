// Sorting of the catalog lists against a live ledgerd: `catalog.list {orderBy}`
// accepts every server sort key of the catalog columns (catalog_columns.dart),
// pages continue one order, and the server's name order is the order that the
// table gives on the client (`compareUk`), so switching between the server mode
// (a paged list) and the client mode (everything loaded) does not reorder the
// rows.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/catalog_columns.dart';
import 'package:oblik/core/ui/grid_sort.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('catalog list sort', () {
    test('every server sort key of the catalog columns is accepted, '
        'groups stay on top', () async {
      final api = server!.api;
      final org = await server.orgId();
      for (final meta in await api.catalogTypes()) {
        for (final c in catalogColumns(meta)) {
          final key = c.sortKey;
          if (key == null) continue;
          for (final ascending in [true, false]) {
            final page = await api.catalogList(
              type: meta.code,
              org: meta.orgScoped ? org : null,
              limit: 500,
              orderBy: key,
              ascending: ascending,
            );
            final groups = page.items.map((i) => i.isGroup).toList();
            final firstElement = groups.indexOf(false);
            if (firstElement >= 0) {
              expect(
                groups.skip(firstElement),
                everyElement(isFalse),
                reason: '${meta.code}.$key: групи завжди вгорі',
              );
            }
          }
        }
      }
    });

    test('name order of the server is the client order (compareUk), '
        'descending is reversed', () async {
      final api = server!.api;
      final org = await server.orgId();
      for (final type in ['counterparty', 'item', 'contract', 'employee']) {
        final meta = (await api.catalogTypes()).firstWhere(
          (t) => t.code == type,
        );
        Future<List<CatalogItem>> list(bool ascending) async => [
          for (final i in (await api.catalogList(
            type: type,
            org: meta.orgScoped ? org : null,
            limit: 1000,
            orderBy: catalogNameSortKey,
            ascending: ascending,
          )).items)
            if (!i.isGroup) i,
        ];
        final asc = await list(true);
        final desc = await list(false);
        expect(asc, isNotEmpty, reason: type);
        final names = [for (final i in asc) i.name];
        final client = [...names]..sort(compareUk);
        expect(names, client, reason: '$type: порядок сервера = compareUk');
        expect(
          [for (final i in desc) i.id],
          [for (final i in asc) i.id].reversed.toList(),
          reason: '$type: ↓ — це ↑ навпаки',
        );
      }
    });

    test('code order: pages of 7 continue the full order', () async {
      final api = server!.api;
      final full = await api.catalogList(
        type: 'counterparty',
        limit: 1000,
        orderBy: catalogCodeSortKey,
        ascending: false,
      );
      final paged = <String?>[];
      for (var offset = 0; offset < full.total; offset += 7) {
        final p = await api.catalogList(
          type: 'counterparty',
          limit: 7,
          offset: offset,
          orderBy: catalogCodeSortKey,
          ascending: false,
        );
        paged.addAll(p.items.map((i) => i.id));
      }
      expect(paged, full.items.map((i) => i.id).toList());
    });

    // The catalog page falls back to the client sort on exactly this
    // answer (catalog_list_page.dart, `_fetch`).
    test('an unknown sort field is refused with 1001', () async {
      final api = server!.api;
      await expectLater(
        api.catalogList(type: 'counterparty', orderBy: 'noSuchField'),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', RpcErrorCode.validation)
              .having((e) => e.message, 'message', contains('noSuchField')),
        ),
      );
    });
  }, skip: skip);
}
