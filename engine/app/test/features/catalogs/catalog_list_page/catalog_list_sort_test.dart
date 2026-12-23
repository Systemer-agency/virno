// Sorting of a catalog list: a paged list sorts on the server
// (`catalog.list {orderBy, ascending}`), a list loaded in full sorts by any
// column on the client; kept as `sort.catalog.<type>`.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/grid_sort.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// The counterparties as the first page of a 250-item catalog.
FakeRpc pagedRpc() {
  final rpc = standardRpc();
  final list = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) async {
    final result = asJsonMap(await list(p));
    if (p['type'] != 'counterparty') return result;
    return {...result, 'total': 250};
  });
  return rpc;
}

/// A real paged counterparty catalog of [n] items named «Партнер NNN»
/// (codes in the reverse order of the names): `limit` / `offset` /
/// `orderBy name|code` / `ascending` as the server answers them.
FakeRpc realPagedRpc(int n) {
  final rpc = standardRpc();
  final list = rpc.handlerOf('catalog.list')!;
  final items = [
    for (var i = 0; i < n; i++)
      {
        'id': 'cp-$i',
        'code': (1000 - i).toString().padLeft(5, '0'),
        'name': 'Партнер ${i.toString().padLeft(3, '0')}',
        'isGroup': false,
        'parent': null,
        'deletionMark': false,
        'data': {'kind': 'LEGAL'},
      },
  ];
  rpc.on('catalog.list', (p) async {
    if (p['type'] != 'counterparty') return list(p);
    final key = p['orderBy'] as String?;
    final asc = p['ascending'] as bool? ?? true;
    final sorted = [...items]
      ..sort((a, b) {
        final k = key ?? 'name';
        final c = (a[k]! as String).compareTo(b[k]! as String);
        return key == null || asc ? c : -c;
      });
    final offset = p['offset'] as int? ?? 0;
    final limit = p['limit'] as int? ?? 100;
    return {
      'items': sorted.skip(offset).take(limit).toList(),
      'total': items.length,
    };
  });
  return rpc;
}

/// Those of [names] the list shows, in the order shown.
List<String> _names(CatalogListHarness list, List<String> names) => [
  for (final n in list.table.columnTexts('Назва'))
    if (names.contains(n)) n,
];

void main() {
  testWidgets('a paged list: a header click reloads in the server order', (
    tester,
  ) async {
    final rpc = pagedRpc();
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    final list = app.catalogList;
    expect(rpc.lastParams('catalog.list').containsKey('orderBy'), isFalse);

    await list.sortBy('Назва');
    var p = rpc.lastParams('catalog.list');
    expect(p['orderBy'], 'name');
    expect(p['ascending'], true);
    expect(p['offset'], 0);
    expect(list.sortArrows(ascending: true), 1);

    await list.sortBy('Назва');
    p = rpc.lastParams('catalog.list');
    expect(p['orderBy'], 'name');
    expect(p['ascending'], false);
    expect(list.sortArrows(ascending: false), 1);
    expect(
      app.store.getString('ui.pref.sort.catalog.counterparty'),
      '{"key":"name","asc":false}',
    );

    // «Завантажити ще» continues in the same order.
    expect(list.loadMoreButton.label, startsWith('Завантажити ще'));
    await list.loadMoreButton.tap();
    p = rpc.lastParams('catalog.list');
    expect(p['orderBy'], 'name');
    expect(p['ascending'], false);
    expect(p['offset'], greaterThan(0));
  });

  testWidgets('a paged list: a data attribute sorts by its field name', (
    tester,
  ) async {
    final rpc = pagedRpc();
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    await app.catalogList.sortBy('ЄДРПОУ / РНОКПП');
    expect(rpc.lastParams('catalog.list')['orderBy'], 'edrpou');
  });

  testWidgets('the stored sort is used for the first load', (tester) async {
    final rpc = pagedRpc();
    await pumpApp(
      tester,
      rpc,
      location: '/catalogs/counterparty',
      store: {
        'session.period': '2026-03',
        'ui.pref.sort.catalog.counterparty': '{"key":"code","asc":false}',
      },
    );
    // The first response shows that the list is paged, so the first page is
    // requested again in the stored order.
    final loads = rpc
        .paramsOf('catalog.list')
        .where((p) => p['type'] == 'counterparty')
        .toList();
    expect(loads.first.containsKey('orderBy'), isFalse);
    expect(loads.last['orderBy'], 'code');
    expect(loads.last['ascending'], false);
    expect(loads.last['offset'], 0);
  });

  testWidgets('a list loaded in full sorts on the client by any column', (
    tester,
  ) async {
    final rpc = standardRpc();
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    final list = app.catalogList;
    final calls = rpc.count('catalog.list');
    final names = [
      for (final c in counterparties)
        if (c['deletionMark'] != true) c['name']! as String,
    ];
    await list.sortBy('Назва');
    await list.sortBy('Назва');
    expect(rpc.count('catalog.list'), calls); // no reload
    expect(_names(list, names), [...names]..sort((a, b) => compareUk(b, a)));
    expect(list.sortArrows(ascending: false), 1);
  });

  testWidgets('an older server without orderBy: the table sorts itself', (
    tester,
  ) async {
    final rpc = pagedRpc();
    final list = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) {
      if (p.containsKey('orderBy')) {
        throw const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка валідації',
        );
      }
      return list(p);
    });
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    await app.catalogList.sortBy('Назва');
    expect(app.screen, showsText('ТОВ «Альфа»'));
    expect(app.catalogList.sortArrows(ascending: true), 1);
    // Further loads no longer send orderBy.
    expect(rpc.lastParams('catalog.list').containsKey('orderBy'), isFalse);
  });

  testWidgets('a small list with a stored server sort loads in the default '
      'order; «unsorted» shows the default order', (tester) async {
    final rpc = realPagedRpc(5);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/counterparty',
      store: {
        'session.period': '2026-03',
        'ui.pref.sort.catalog.counterparty': '{"key":"name","asc":false}',
      },
    );
    final list = app.catalogList;
    final names = [for (var i = 0; i < 5; i++) 'Партнер 00$i'];
    final loads = rpc
        .paramsOf('catalog.list')
        .where((p) => p['type'] == 'counterparty');
    expect(loads.single.containsKey('orderBy'), isFalse);
    expect(_names(list, names), names.reversed.toList());
    expect(list.sortArrows(ascending: false), 1);

    await list.sortBy('Назва'); // ↓ → unsorted
    expect(list.sortArrows(ascending: false), 0);
    expect(_names(list, names), names);
  });

  testWidgets('a paged list: the last page reloads the list in the default '
      'order, the sort and the cursor stay', (tester) async {
    final rpc = realPagedRpc(130);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/counterparty',
      store: {
        'session.period': '2026-03',
        'ui.pref.sort.catalog.counterparty': '{"key":"name","asc":false}',
      },
    );
    final list = app.catalogList;
    final table = list.table;
    expect(rpc.lastParams('catalog.list')['orderBy'], 'name');
    expect(app.screen, showsText('Партнер 129')); // first in ↓
    expect(table.columnTexts('Назва').first, 'Партнер 129');
    await table.rowWithText('Партнер 127').select();

    await list.loadMoreButton.tap();
    final last = rpc.lastParams('catalog.list');
    expect(last.containsKey('orderBy'), isFalse);
    expect(last['limit'], 130);
    expect(app.screen, hidesTextContaining('Завантажити ще'));
    expect(list.sortArrows(ascending: false), 1);
    final top = [for (var i = 129; i > 120; i--) 'Партнер $i'];
    expect(_names(list, top), top);
    expect(table.columnTexts('Назва').take(top.length), top);
    String selectedName() => table.columnTexts('Назва')[table.selectedPosition];
    expect(selectedName(), 'Партнер 127');

    // The list is now fully loaded, so «unsorted» shows the server's default
    // order.
    await list.sortBy('Назва');
    expect(table.columnTexts('Назва').first, 'Партнер 000');
    expect(selectedName(), 'Партнер 127');
  });
}
