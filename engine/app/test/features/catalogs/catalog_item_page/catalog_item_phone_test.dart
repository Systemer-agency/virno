// Tests the card of a catalog item with a table part on a phone: the rows,
// shown as cards, are in the card's single scroll at their own height
// (`FormBody.restGrows`), as in the form of a document, not in a separately
// scrolling box under the fields. The type belongs to a made-up module: the
// card knows no type by its code.
import 'dart:async';

import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_grid/form_body.dart';
import 'package:oblik/shell/routes.dart';

import '../../../core/ui/form_grid/form_grid_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _cellarId = '0192f000-0000-7000-8000-0000000000c7';

/// «Погріб», a catalog of a made-up module: its region and the bottles kept
/// there (the name is the standard field of every catalog).
final _cellarType = <String, Object?>{
  'code': 'tasting.cellar',
  'label': 'Погріб',
  'labelPlural': 'Погреби',
  'module': 'tasting',
  'fields': [
    {'name': 'region', 'label': 'Регіон', 'kind': 'STRING'},
  ],
  'tables': [
    {
      'name': 'bottles',
      'label': 'Пляшки',
      'fields': [
        {'name': 'wine', 'label': 'Вино', 'kind': 'STRING', 'required': true},
        {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY', 'required': true},
        {'name': 'price', 'label': 'Ціна', 'kind': 'AMOUNT'},
      ],
    },
  ],
};

JsonMap _cellar(int rows) => {
  'id': _cellarId,
  'type': 'tasting.cellar',
  'code': 'ПГ-001',
  'name': 'Північний погріб',
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'version': 1,
  'data': {
    'region': 'Кахетія',
    'bottles': [
      for (var i = 0; i < rows; i++)
        {'wine': 'Сапераві ${i + 1}', 'qty': '${i + 1}', 'price': '250.00'},
    ],
  },
};

FakeRpc _rpc(int rows) => standardRpc()
  ..onValue('meta.catalogTypes', [...catalogTypes, _cellarType])
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', page([]))
  ..on('catalog.get', (_) => _cellar(rows));

Future<TestApp> _open(WidgetTester tester, int rows, Size window) async {
  final app = await pumpApp(
    tester,
    _rpc(rows),
    location: AppRoutes.catalog('tasting.cellar'),
    window: window,
  );
  unawaited(
    app.router.push(AppRoutes.catalogItem('tasting.cellar', _cellarId)),
  );
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  testWidgets('a phone: thirty bottles as cards in the one scroll of the '
      'card, built a window ahead, the box as tall as the cards', (
    tester,
  ) async {
    final app = await _open(tester, 30, WindowSize.phone);
    final grid = app.catalogItem.tables.grid;
    expect(grid.showsCards, isTrue);
    expect(grid.rowCount, 30);
    // Every row card is in the scroll of the catalog card, none in a separate
    // box: it lies where its number puts it, below the window too.
    final first = grid.row(0).rect.top;
    final ahead = first + WindowSize.phone.height;
    for (
      var (r, top) = (0, first);
      top + RowCard.collapsedHeight <= ahead;
      r++, top += RowCard.collapsedHeight
    ) {
      expect(grid.row(r).exists, isTrue, reason: 'картка ${r + 1}');
      expect(grid.row(r).rect.top, top, reason: 'картка ${r + 1}');
    }
    final body = app.catalogItem.first(FormBodyHarness.kind);
    expect(
      body.boxOf(FormBody.restKey).height,
      greaterThan(30 * RowCard.collapsedHeight),
    );
    // The last card is reached by the scroll of the card.
    await body.scrollToBox(FormBody.restKey);
    expect(grid.cell(29, 'Вино').text, 'Сапераві 30');
  });

  testWidgets('a phone with the table chosen: the box of the table part as '
      'before, it scrolls its rows itself', (tester) async {
    final app = await _open(tester, 12, WindowSize.phone);
    final grid = app.catalogItem.tables.grid;
    await grid.layoutToggle.ensureVisible();
    await grid.layoutToggle.table();
    expect(grid.showsCards, isFalse);
    final body = app.catalogItem.first(FormBodyHarness.kind);
    expect(
      body.boxOf(FormBody.restKey).height,
      lessThan(WindowSize.phone.height),
    );
  });

  testWidgets('the desktop: the table part takes the rest of the pane, as '
      'before', (tester) async {
    final app = await _open(tester, 12, const Size(1280, 700));
    final grid = app.catalogItem.tables.grid;
    expect(grid.showsCards, isFalse);
    final body = app.catalogItem.first(FormBodyHarness.kind);
    expect(body.boxOf(FormBody.restKey).bottom, lessThanOrEqualTo(700));
  });
}
