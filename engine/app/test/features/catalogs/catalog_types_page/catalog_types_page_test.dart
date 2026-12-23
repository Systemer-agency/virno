// «Довідники» (`CatalogTypesPage`): the list of catalog types; ↓ and Enter
// open a catalog.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'catalog_types_page_harness.dart';

void main() {
  testWidgets('catalog types list opens a catalog with Enter', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/catalogs');
    final types = app.harness(CatalogTypesPageHarness.kind);
    expect(types, showsText('Контрагенти'));
    expect(app.screen, showsText('Контрагенти'));
    expect(app.screen, showsText('Номенклатура', times: null));
    // The rows are Організації, Контрагенти, …; move to the second and open it.
    final keys = types.keys;
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.enter();
    expect(app.location, '/catalogs/counterparty');
  });

  // «Довідники» lists the catalogs that the organization's menu has in its
  // «Довідники» section: the server leaves out those whose module does not
  // apply to the profile (a ФОП of the 1st group has no warehouses of a stock
  // module it does not keep). With «Показати всі розділи», every type is
  // listed.
  testWidgets('lists only the catalogs that apply to the organization', (
    tester,
  ) async {
    Map<String, Object> item(String code, String label) => {
      'kind': 'CATALOG',
      'code': code,
      'label': label,
      'order': 0,
    };
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('meta.sections', [
        {
          'code': 'catalogs',
          'label': 'Довідники',
          'icon': 'folder',
          'accent': 'SERVICE',
          'order': 140,
          'help': 'catalogs',
          'visible': true,
          'groups': [
            {
              'code': 'catalogs',
              'label': 'Довідники',
              'items': [
                item('organization', 'Організації'),
                item('counterparty', 'Контрагенти'),
                item('item', 'Номенклатура'),
              ],
            },
          ],
        },
      ]),
      location: '/catalogs',
    );
    final types = app.harness(CatalogTypesPageHarness.kind);
    expect(types, showsText('Контрагенти'));
    expect(types, showsText('Номенклатура', times: null));
    expect(types, hidesText('Склади'));
    expect(types.table.rowCount, 3);
  });

  // The list search also finds a name written with «'» when the query has «ʼ»
  // or «’».
  testWidgets('the search finds a name with any apostrophe', (tester) async {
    final app = await pumpApp(
      tester,
      typesRpc([
        ...catalogTypes,
        {
          'code': 'computer',
          'label': "Комп'ютер",
          'labelPlural': "Комп'ютерна техніка",
          'hierarchical': false,
          'orgScoped': false,
          'fields': <Object>[],
        },
      ]),
      location: '/catalogs',
    );
    final types = app.harness(CatalogTypesPageHarness.kind);
    for (final typed in ['Компʼют', 'Комп’ют', "Комп'ют"]) {
      await types.search(typed);
      expect(types, showsText("Комп'ютерна техніка"), reason: typed);
      expect(types, hidesText('Контрагенти'), reason: typed);
    }
  });

  // A name is found by its letters in their order and by the starts of its
  // words; the matches come first.
  testWidgets('the search finds by the letters in their order', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/catalogs');
    final types = app.harness(CatalogTypesPageHarness.kind);
    await types.search('нмкл');
    expect(types.table.rowCount, 1);
    expect(types.table.row(0).cellTexts.first, 'Номенклатура');
    await types.search('склд');
    expect(types.table.row(0).cellTexts.first, 'Склади');
    await types.search('ххх');
    expect(types.table.isEmpty, isTrue);
  });

  // A loose match never pushes a closer one down, wherever it is in the list.
  // The order is: the exact name, then the start of a name, then part of a
  // word, then the starts of words, then the letters.
  testWidgets('a loose match never stands before a closer one', (tester) async {
    Map<String, Object> type(String code, String plural) => {
      'code': code,
      'label': plural,
      'labelPlural': plural,
      'hierarchical': false,
      'orgScoped': false,
      'fields': <Object>[],
    };
    final app = await pumpApp(
      tester,
      typesRpc([
        type('classifier', 'Класифікатор інвестицій'),
        type('cash_kinds', 'Каси і сейфи'),
        type('cash_book', 'Каса сировини'),
        type('tills', 'Робочі каси'),
        type('cash', 'Каси'),
      ]),
      location: '/catalogs',
    );
    final types = app.harness(CatalogTypesPageHarness.kind);
    await types.search('каси');
    expect(
      [for (var i = 0; i < types.table.rowCount; i++) types.table.row(i)]
          .map((r) => r.cellTexts.first)
          .toList(),
      [
        'Каси', // the name
        'Каси і сейфи', // the start of the name
        'Робочі каси', // a part of a word
        'Каса сировини', // the starts of words: «ка» + «си»
        'Класифікатор інвестицій', // the letters in their order
      ],
    );
  });
}

/// A fake server whose catalog types are [types] and whose menu lists every one
/// of them in «Довідники» (the page shows the catalogs of the organization's
/// menu).
FakeRpc typesRpc(List<Map<String, Object?>> types) => standardRpc()
  ..onValue('meta.catalogTypes', types)
  ..onValue('meta.sections', [
    {
      'code': 'catalogs',
      'label': 'Довідники',
      'order': 140,
      'visible': true,
      'groups': [
        {
          'code': 'catalogs',
          'label': 'Довідники',
          'items': [
            for (final t in types)
              {'kind': 'CATALOG', 'code': t['code'], 'label': t['labelPlural']},
          ],
        },
      ],
    },
  ]);
