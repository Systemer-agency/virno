import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// Back from the card of an item, the list shows that item: its row is
/// selected, glides into view and, if the item is new or changed, carries the
/// «just changed» mark for a moment.

const _newId = '0192f000-0000-7000-8000-0000000000a9';

/// A fake server of counterparties that the card writes into: `catalog.list`
/// reads the rows as they are now, and `catalog.save` changes them.
FakeRpc _rpc(List<JsonMap> rows) => standardRpc()
  ..on('catalog.list', (p) {
    if (p['type'] != 'counterparty') return {'items': <Object?>[], 'total': 0};
    final shown = [
      for (final r in rows)
        if (r['deletionMark'] != true) r,
    ];
    return {'items': shown, 'total': shown.length};
  })
  ..on('catalog.get', (p) => rows.firstWhere((r) => r['id'] == p['id']))
  ..on('catalog.save', (p) {
    final item = asJsonMap(p['item']);
    final id = item['id'] as String? ?? _newId;
    final i = rows.indexWhere((r) => r['id'] == id);
    final saved = <String, Object?>{
      if (i >= 0) ...rows[i],
      ...item,
      'id': id,
      'deletionMark': false,
      'version': i >= 0 ? ((rows[i]['version'] as int? ?? 1) + 1) : 1,
    };
    if (i >= 0) {
      rows[i] = saved;
    } else {
      rows.add(saved);
    }
    return saved;
  });

List<JsonMap> _rows() => [
  for (final c in counterparties) {...c},
];

void main() {
  testWidgets('an item changed in its card: its row is marked when the '
      'list comes back', (tester) async {
    final rows = _rows();
    final app = await pumpApp(
      tester,
      _rpc(rows),
      location: '/catalogs/counterparty',
    );
    final list = app.catalogList;
    await list.open('ТОВ «Альфа»');
    final card = app.catalogItem;
    await card.field('name').enterText('ТОВ «Альфа-Плюс»');
    await card.saveAndClose();

    expect(app.location, '/catalogs/counterparty');
    expect(app.screen, showsText('ТОВ «Альфа-Плюс»'));
    expect(list.selectedId, alphaId);
    expect(list.lastMarkedIds, [alphaId]);
  });

  testWidgets('an item opened and closed without a change: the cursor on '
      'it, no mark', (tester) async {
    final rows = _rows();
    final app = await pumpApp(
      tester,
      _rpc(rows),
      location: '/catalogs/counterparty',
    );
    final list = app.catalogList;
    await list.open('ТОВ «Альфа»');
    await app.catalogItem.close();

    expect(app.location, '/catalogs/counterparty');
    expect(list.selectedId, alphaId);
    expect(list.lastMarkedIds, isEmpty);
  });

  testWidgets('a new item: the row new to the list is selected and marked', (
    tester,
  ) async {
    final rows = _rows();
    final app = await pumpApp(
      tester,
      _rpc(rows),
      location: '/catalogs/counterparty',
    );
    final list = app.catalogList;
    await list.create();
    final card = app.catalogItem;
    await card.field('name').enterText('ТОВ «Гамма»');
    await card.field('edrpou').enterText('30000003');
    await card.field('kind').choose('Юридична особа');
    await card.saveAndClose();

    expect(app.location, '/catalogs/counterparty');
    expect(app.screen, showsText('ТОВ «Гамма»'));
    expect(list.selectedId, _newId);
    expect(list.lastMarkedIds, [_newId]);
  });
}
