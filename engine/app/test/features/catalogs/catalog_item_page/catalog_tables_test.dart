// Tests the table parts of a catalog item card (`CatalogTypeMeta.tables`): the
// document grid below the fields, its keys, pickers with the row's choice
// context, `choice.links.calculate` on a cell, columns by `hidden` /
// `visibleWhen` / `required`, the rows in `catalog.save` and the server's 1001
// at `data.<table>[i].<field>`.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/change_poller.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/catalog_card.dart';
import 'package:oblik/features/catalogs/catalog_item_dialog/catalog_item_dialog.dart';
import 'package:oblik/features/catalogs/catalog_item_page/catalog_item_page.dart';
import 'package:oblik/features/catalogs/catalog_item_page/catalog_tables.dart';
import 'package:oblik/features/history/diff_view.dart';
import 'package:oblik/features/history/history_models.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_catalog_tables.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc({JsonMap? bom}) {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      bomType,
      personType,
      historyType,
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..onValue('doc.list', page([]))
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on('catalog.get', (p) {
      if (p['id'] == personId) return personJson();
      if (p['id'] == bomId) return bom ?? bomJson();
      return [...items, ...materials].firstWhere((i) => i['id'] == p['id']);
    })
    ..on(
      'catalog.save',
      (p) => {
        ...asJsonMap(p['item']),
        'id': asJsonMap(p['item'])['id'] ?? sugarId,
        'version': 2,
      },
    );
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] != 'item') return base(p);
    final search = (p['search'] as String?)?.toLowerCase();
    return page([
      for (final m in materials)
        if (search == null ||
            m['name'].toString().toLowerCase().contains(search))
          m,
    ]);
  });
  return rpc;
}

/// Pumps the form of catalog [type] (item [id]) and returns it once the
/// metadata is loaded.
Future<CatalogItemHarness> _pumpForm(
  WidgetTester tester,
  FakeRpc rpc,
  String type, {
  String? id,
  Size size = const Size(1600, 1000),
}) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final container = ProviderContainer(
    overrides: [
      rpcProvider.overrideWithValue(rpc),
      keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
      // The container outlives the test body, so this poller never starts and
      // leaves no timer behind (pumpApp disposes its own).
      changePollerProvider.overrideWith((ref) => ChangePoller(rpc: rpc)),
      catalogCardOpenerProvider.overrideWithValue(openCatalogCard),
    ],
  );
  addTearDown(container.dispose);
  final metas = await container.read(catalogTypesProvider.future);
  await container.read(organizationsProvider.future);
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        supportedLocales: const [Locale('uk', 'UA')],
        locale: const Locale('uk', 'UA'),
        home: Scaffold(
          body: CatalogItemForm(
            meta: metas.firstWhere((m) => m.code == type),
            id: id,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(CatalogItemHarness.kind);
}

/// The card of a catalog item opened in a dialog (`catalog-dialog:<type>`).
CatalogItemDialogHarness _cardDialog(Harness screen, String type) =>
    screen.cardOf(type);

/// Rows of [table] in the last `catalog.save`.
List<JsonMap> _savedRows(FakeRpc rpc, String table) {
  final item = asJsonMap(rpc.lastParams('catalog.save')['item']);
  return [
    for (final r in asJsonList(asJsonMap(item['data'])[table])) asJsonMap(r),
  ];
}

void main() {
  test('CatalogTypeMeta reads the table parts of meta.catalogTypes', () {
    final meta = CatalogTypeMeta.fromJson(bomType);
    expect([for (final t in meta.tables) t.name], ['materials', 'waste']);
    expect(meta.table('materials')!.label, 'Матеріали');
    expect(meta.table('materials')!.fields.first.refType, 'item');
    expect(meta.table('nope'), isNull);
    expect(
      CatalogTypeMeta.fromJson(const {'code': 'x', 'fields': <Object?>[]})
          .tables,
      isEmpty,
    );
  });

  test('row edits copy the data; required cells are checked per row', () {
    final data = asJsonMap(bomJson()['data']);
    final added = withCatalogRowInserted(data, 'materials', 1, {'qty': '1'});
    expect(catalogTableRows(data, 'materials'), hasLength(1));
    expect(catalogTableRows(added, 'materials'), hasLength(2));
    final set = withCatalogCell(
      added,
      'materials',
      1,
      'item',
      sugarId,
      repr: 'Цукор',
    );
    expect(catalogTableRows(set, 'materials')[1][r'item$'], 'Цукор');
    expect(catalogTableRows(added, 'materials')[1]['item'], isNull);
    final moved = withCatalogRowMoved(set, 'materials', 1, 0);
    expect(catalogTableRows(moved, 'materials').first['item'], sugarId);
    final removed = withCatalogRowRemoved(moved, 'materials', 0);
    expect(catalogTableRows(removed, 'materials').single['item'], flourId);
    expect(catalogTableRows(data, 'waste'), isEmpty);

    final meta = CatalogTypeMeta.fromJson(bomType);
    expect(validateCatalogTables(meta, added), {
      'materials[1].item': 'Матеріали, рядок 2: не заповнено поле «Матеріал»',
    });
    // A table the server fills is not checked.
    expect(
      catalogTableReadOnly(CatalogTypeMeta.fromJson(historyType).tables.single),
      isTrue,
    );
    expect(catalogTableReadOnly(meta.tables.first), isFalse);

    // A read-only table is shown only when it has rows.
    final history = CatalogTypeMeta.fromJson(historyType);
    expect(catalogTablesShown(history, const {}), isEmpty);
    expect(
      catalogTablesShown(history, {
        'estimateHistory': [
          {'usefulLife': 36},
        ],
      }),
      hasLength(1),
    );
    expect(catalogTablesShown(meta, const {}), hasLength(2));
  });

  testWidgets('a BOM: two materials from the keyboard, picker with the row, '
      'choice.links.calculate on the cell, the rows in catalog.save', (
    tester,
  ) async {
    final rpc = _rpc();
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    final tables = card.tables;
    final grid = tables.grid;
    expect(tables.tab('materials').text, 'Матеріали (1)');
    expect(tables.tab('waste').text, 'Зворотні відходи (0)');
    // Required columns are marked, the service column is not shown.
    expect(grid.columns, containsAll(['Матеріал *', 'Норма *']));
    expect(card, hidesText('Службове'));
    expect(grid.cell(0, 'Матеріал').text, 'Борошно пшеничне');
    expect(grid.cell(0, 'Норма').text, '0,650');

    await grid.select(0, 'Матеріал');
    // Ins: a new row, the cursor in its first column.
    await grid.insertRow();
    expect(tables.tab('materials').text, 'Матеріали (2)');
    expect(grid.currentCell, (1, 0));

    await grid.openPicker();
    final picker = card.screen.picker;
    expect(picker.title, 'Вибір: Номенклатура');
    final choice = asJsonMap(rpc.lastParams('catalog.list')['choice']);
    expect(choice['form'], 'catalog:production.bom');
    expect(choice['field'], 'item');
    expect(choice['table'], 'materials');
    expect(choice['row'], isA<Map<String, Object?>>());
    expect(asJsonMap(choice['values'])['product'], breadId);
    await picker.search('цук');
    await picker.chooseSelected();
    expect(grid.cell(1, 'Матеріал').text, 'Цукор');
    expect(rpc.lastParams('choice.links.calculate')['changed'], [
      'materials[1].item',
    ]);
    expect(
      rpc.lastParams('choice.links.calculate').containsKey('table'),
      isFalse,
    );
    // The picker moved the cursor on to «Норма».
    expect(grid.currentCell, (1, 1));
    await grid.typeCell('0,05');
    expect(grid.cell(1, 'Норма').text, '0,050');

    await card.save();
    expect(rpc.count('catalog.save'), 1);
    final rows = _savedRows(rpc, 'materials');
    expect(rows, hasLength(2));
    expect(rows[0]['item'], flourId);
    expect(rows[1]['item'], sugarId);
    expect(rows[1]['qty'], '0.050');
    // The grid keeps its cursor after saving.
    expect(grid.currentCell, (1, 1));

    // Ctrl+↑ moves the row, Del removes it.
    await grid.select(1, 'Матеріал');
    await grid.moveRowUp();
    expect(grid.currentCell, (0, 0));
    await grid.deleteRow();
    expect(tables.tab('materials').text, 'Матеріали (1)');
    expect(grid, hidesText('Цукор'));
  });

  testWidgets('typing in a reference cell of a table part opens the list '
      'under the cell with the row\'s choice; Enter goes on to «Норма»', (
    tester,
  ) async {
    final rpc = _rpc();
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    final grid = card.tables.grid;
    await grid.select(0, 'Матеріал');
    await grid.insertRow();
    await grid.typeLikeBrowser('цук');
    await card.screen.awaitRefSuggest();
    expect(card.screen.picker, isNotShown);
    expect(grid.suggest.rows, ['Цукор']);
    final choice = asJsonMap(rpc.lastParams('catalog.list')['choice']);
    expect((choice['table'], choice['field']), ('materials', 'item'));
    await grid.keys.enter();
    expect(grid.isSuggesting, isFalse);
    expect(grid.cell(1, 'Матеріал').text, 'Цукор');
    expect(grid.currentCell, (1, 1));
  });

  testWidgets('a column with visibleWhen on a card field follows it', (
    tester,
  ) async {
    final rpc = _rpc();
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    expect(card, hidesText('Примітка про відходи'));
    await card.field('withWaste').toggle();
    expect(card.tables.grid.columns, contains('Примітка про відходи'));
    expect(card, showsText('Примітка про відходи'));
  });

  testWidgets('a person\'s education: an enum, a text and a year typed; '
      'Ctrl+PgDn switches the tables', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.catalogItem('person', personId),
    );
    final tables = app.catalogItem.tables;
    expect(tables.tab('children').text, 'Діти (0)');
    expect(tables.tab('education').text, 'Освіта (0)');
    // The empty grid takes the focus on a click, and Ctrl+PgDn moves on to
    // «Освіта».
    await tables.grid.first(EmptyStateHarness.kind).tap();
    await tables.tabs.next();
    final grid = tables.grid;
    expect(grid.columns, contains('Рівень освіти *'));

    await grid.insertRow();
    expect(tables.tab('education').text, 'Освіта (1)');
    await grid.enter();
    expect(grid.isEnumMenuOpen, isTrue);
    await grid.chooseEnum('BACHELOR');
    expect(grid.cell(0, 'Рівень освіти').text, 'Бакалавр');
    expect(grid.currentCell, (0, 1));
    await grid.typeCell('Київський національний університет');
    await grid.typeCell('2015');

    await app.catalogItem.save();
    expect(_savedRows(rpc, 'education'), [
      {
        'level': 'BACHELOR',
        'institution': 'Київський національний університет',
        'year': 2015,
      },
    ]);
    expect(_savedRows(rpc, 'children'), isEmpty);
  });

  testWidgets('a blank required cell stops the save; the server\'s 1001 at '
      'data.<table>[i].<field> marks the cell and shows its table', (
    tester,
  ) async {
    final rpc = _rpc(
      bom: bomJson(
        rows: [
          {'qty': '1.000'},
        ],
      ),
    );
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    final tables = card.tables;
    await card.save();
    expect(rpc.count('catalog.save'), 0);
    const blank = 'Матеріали, рядок 1: не заповнено поле «Матеріал»';
    expect(card.screen, showsTextContaining(blank, times: null));
    expect(card.errorBanner.counter, '1 помилка');
    expect(tables.grid.cellError(0, 'Матеріал'), blank);
    expect(card.screen, showsTooltip(blank));

    // The server's errors in the other table: its tab is shown.
    rpc.onError(
      'catalog.save',
      const RpcException(
        code: RpcErrorCode.validation,
        message: 'Помилка перевірки даних',
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {
              'field': 'data.waste[0].qty',
              'message':
                  'Зворотні відходи, рядок 1: не заповнено поле «Кількість»',
            },
          ],
        },
      ),
    );
    await tables.grid.select(0, 'Норма');
    await tables.grid.keys.home();
    await tables.grid.openPicker();
    await card.screen.picker.chooseSelected();
    expect(tables.grid.cell(0, 'Матеріал').text, 'Борошно пшеничне');
    await card.save();
    expect(rpc.count('catalog.save'), 1);
    expect(tables.grid.tableName, 'waste');
    expect(tables.grid.columns, contains('Кількість *'));
    expect(
      card,
      showsTooltip('Є помилки в рядках'),
      reason: 'the tab of the table with errors says so',
    );

    // An error in a row of the shown tab marks its cell.
    rpc.onError(
      'catalog.save',
      const RpcException(
        code: RpcErrorCode.validation,
        message: 'Помилка перевірки даних',
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {
              'field': 'data.materials[0].qty',
              'message':
                  'Матеріали, рядок 1: поле «Норма»: некоректна '
                  'кількість',
            },
          ],
        },
      ),
    );
    await tables.show('materials');
    await card.save();
    expect(tables.grid.columns, contains('Норма *'));
    const wrong = 'Матеріали, рядок 1: поле «Норма»: некоректна кількість';
    expect(tables.grid.cellError(0, 'Норма'), wrong);
    expect(card.screen, showsTooltip(wrong));
  });

  testWidgets('a failed save leads through its errors: the field first, F8 '
      'to the cell of the table part and round; an error without a field — '
      'the banner takes the keyboard', (tester) async {
    final rpc = _rpc()
      ..onError(
        'catalog.save',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'data.waste[0].qty',
                'message':
                    'Зворотні відходи, рядок 1: не заповнено поле «Кількість»',
              },
              {'field': 'name', 'message': 'Назва вже є в довіднику'},
            ],
          },
        ),
      );
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    await card.save();
    final banner = card.errorBanner;
    expect(banner.counter, '2 помилки');
    expect(card.name.hasFocus, isTrue);
    await card.nextError();
    final grid = card.tables.grid;
    expect(grid.tableName, 'waste');
    expect(grid.hasFocus, isTrue);
    expect(grid.currentColumn, startsWith('Кількість'));
    await card.nextError();
    expect(card.name.hasFocus, isTrue);
    await card.previousError();
    expect(card.tables.grid.hasFocus, isTrue);

    rpc.onError(
      'catalog.save',
      const RpcException(
        code: RpcErrorCode.businessRule,
        message: 'Специфікацію використано в проведених документах',
      ),
    );
    await card.save();
    expect(card.errorBanner.counter, isNull);
    expect(card.errorBanner.hasFocus, isTrue);
  });

  testWidgets('an invalid cell being edited stops Ctrl+S with the cell open', (
    tester,
  ) async {
    final rpc = _rpc();
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    final grid = card.tables.grid;
    await grid.select(0, 'Норма');
    await grid.edit();
    await grid.editor.enterText('1,2,3');
    await card.save();
    expect(rpc.count('catalog.save'), 0);
    expect(grid.editor, isShown);
  });

  testWidgets('a table the server fills is read-only: no row buttons, '
      'Ins adds nothing', (tester) async {
    final rpc = _rpc()
      ..on(
        'catalog.get',
        (_) => {
          'id': bomId,
          'type': 'tool',
          'code': 'І-1',
          'name': 'Дриль',
          'isGroup': false,
          'deletionMark': false,
          'data': {
            'estimateHistory': [
              {'validFrom': '2026-01-01', 'usefulLife': 36},
            ],
          },
        },
      );
    final card = await _pumpForm(tester, rpc, 'tool', id: bomId);
    final tables = card.tables;
    expect(tables.tab('estimateHistory').text, 'Зміни параметрів (1)');
    expect(tables.addRowButton, isNotShown);
    await tables.grid.select(0, 'Строк, міс.');
    await tables.grid.insertRow();
    await tables.grid.deleteRow();
    expect(tables.tab('estimateHistory').text, 'Зміни параметрів (1)');
  });

  // `fieldStates` of `catalog.get` use the same paths as in a document: the
  // table part and a cell of a row.
  testWidgets('a table part the server locks for this item: no row buttons, '
      'Ins adds nothing', (tester) async {
    final rpc = _rpc(
      bom: {
        ...bomJson(),
        'fieldStates': {
          'materials': {'readOnly': true},
        },
      },
    );
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    final tables = card.tables;
    expect(tables.grid.isReadOnly, isTrue);
    expect(tables.addRowButton, isNotShown);
    await tables.grid.select(0, 'Норма');
    await tables.grid.insertRow();
    await tables.grid.edit();
    expect((tables.grid.rowCount, tables.grid.isEditing), (1, false));
  });

  testWidgets('a cell the server locks does not open; the rest of the row '
      'is edited', (tester) async {
    final rpc = _rpc(
      bom: {
        ...bomJson(),
        'fieldStates': {
          'materials/0/qty': {'readOnly': true},
        },
      },
    );
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    final grid = card.tables.grid;
    expect(grid.isReadOnly, isFalse);
    await grid.select(0, 'Норма');
    await grid.edit();
    expect(grid.isEditing, isFalse);
    // A new row has no state of the server: its cell opens.
    await grid.insertRow();
    expect(grid.rowCount, 2);
    await grid.select(1, 'Норма');
    await grid.edit();
    expect(grid.isEditing, isTrue);
    await grid.cancelEdit();
  });

  testWidgets('a read-only table without rows is not shown', (tester) async {
    final rpc = _rpc()
      ..on(
        'catalog.get',
        (_) => {
          'id': bomId,
          'type': 'tool',
          'code': 'І-1',
          'name': 'Дриль',
          'isGroup': false,
          'deletionMark': false,
          'data': <String, Object?>{},
        },
      );
    final card = await _pumpForm(tester, rpc, 'tool', id: bomId);
    expect(card.tables, isNotShown);
    expect(card.count(TableSectionGridHarness.kind), 0);
  });

  testWidgets('the card in a dialog (create from a picker) has its tables; '
      'Ctrl+Enter saves the rows and closes', (tester) async {
    final rpc = _rpc()
      ..on(
        'catalog.new',
        (p) => {
          'item': {
            'type': 'production.bom',
            'code': '',
            'name': p['name'] ?? '',
            'isGroup': false,
            'deletionMark': false,
            'data': {'org': orgId, 'qtyBase': '1', 'product': breadId},
          },
        },
      );
    CatalogItem? result;
    await initializeDateFormatting('uk_UA');
    tester.view.physicalSize = const Size(1280, 700);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          rpcProvider.overrideWithValue(rpc),
          keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
          catalogCardOpenerProvider.overrideWithValue(openCatalogCard),
        ],
        child: MaterialApp(
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          supportedLocales: const [Locale('uk', 'UA')],
          locale: const Locale('uk', 'UA'),
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                key: const Key('open'),
                onPressed: () async => result = await showCatalogItemDialog(
                  context,
                  type: 'production.bom',
                  initialName: 'Хліб',
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      ),
    );
    final screen = ScreenHarness(tester);
    await screen.byKey(ButtonHarness.kind, const Key('open')).tap();
    final dialog = _cardDialog(screen, 'production.bom');
    expect(dialog, isShown);
    // A new card opens quick: the table parts are under «Усі реквізити».
    expect(dialog.first(CatalogItemHarness.kind).tables, isNotShown);
    await dialog.toggleAllFields();
    final card = dialog.first(CatalogItemHarness.kind);
    expect(card.tables.tab('materials').text, 'Матеріали (0)');
    await card.tables.addRowButton.tap();
    await card.tables.grid.openPicker();
    await screen.picker.chooseSelected();
    await card.tables.grid.typeCell('2');
    await card.saveAndClose();
    expect(screen.dialogCount, 0);
    expect(_savedRows(rpc, 'materials'), [
      {'item': flourId, r'item$': 'Борошно пшеничне', 'qty': '2.000'},
    ]);
    expect(catalogTableRows(result!.data, 'materials'), hasLength(1));
  });

  testWidgets('Ins in the picker of a cell creates the item with the row\'s '
      'choice context and puts it into the row', (tester) async {
    final rpc = _rpc()
      ..on(
        'catalog.new',
        (p) => {
          'item': {
            'type': 'item',
            'code': '',
            'name': p['name'] ?? '',
            'isGroup': false,
            'deletionMark': false,
            'data': {'kind': 'MATERIAL'},
          },
        },
      )
      ..on(
        'catalog.save',
        (p) => {...asJsonMap(p['item']), 'id': sugarId, 'version': 1},
      );
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    final grid = card.tables.grid;
    await grid.select(0, 'Матеріал');
    await grid.insertRow();
    await grid.openPicker();
    final picker = card.screen.picker;
    await picker.search('Сіль');
    await picker.create();
    final itemCard = _cardDialog(card.screen, 'item');
    expect(itemCard, isShown);
    final sent = rpc.lastParams('catalog.new');
    expect(sent['type'], 'item');
    expect(sent['name'], 'Сіль');
    final choice = asJsonMap(sent['choice']);
    expect(choice['table'], 'materials');
    expect(choice['field'], 'item');
    await itemCard.first(CatalogItemHarness.kind).saveAndClose();
    expect(itemCard, isNotShown);
    expect(grid.cell(1, 'Матеріал').text, 'Сіль');
    expect(card.tables.tab('materials').text, 'Матеріали (2)');
  });

  testWidgets('history: the versions name the table, a version shows its '
      'rows', (tester) async {
    final rpc = _rpc()
      ..onValue('catalog.version.list', [
        {
          'version': 2,
          'action': 'SAVE',
          'actionLabel': 'Змінено',
          'changedAt': '2026-03-02T09:00:00Z',
          'user': {'id': orgId, 'name': 'Олег Петренко'},
          'summary': {
            'fields': 0,
            'tables': {
              'materials': {'added': 0, 'removed': 0, 'changed': 1},
            },
          },
        },
      ])
      ..on('catalog.version.get', (_) => bomJson())
      ..onValue('catalog.version.diff', _bomDiff);
    final card = await _pumpForm(tester, rpc, 'production.bom', id: bomId);
    await card.openHistory();
    final history = card.screen.byKey(
      AppDialogHarness.kind,
      const Key('catalog-history'),
    );
    expect(history, isShown);
    expect(history, showsText('Матеріали: змінено 1 рядок'));

    await history
        .first(DenseTableHarness.kind)
        .rowWithText('Олег Петренко')
        .select();
    await history.keys.enter();
    final version = card.screen.byKey(
      AppDialogHarness.kind,
      const Key('catalog-version'),
    );
    expect(version, isShown);
    expect(
      version.byKey(WidgetHarness.kind, const Key('version-table-materials')),
      isShown,
    );
    expect(version, showsText('Борошно пшеничне'));
  });

  testWidgets('history: a catalog diff shows the changed and added rows', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: DiffView(diff: DiffResult.fromJson(_bomDiff))),
      ),
    );
    await tester.pumpAndSettle();
    final diff = ScreenHarness(tester).first(WidgetHarness.ofType<DiffView>());
    expect(diff, showsText('Матеріали: додано 1, вилучено 0, змінено 1'));
    expect(diff, showsText('Норма: 0,6 → 0,65'));
    expect(diff, showsText('Матеріал: Дріжджі; Норма: 0,01'));
  });
}

/// `catalog.version.diff` of a BOM whose materials changed, as the server returns it.
final _bomDiff = <String, Object?>{
  'entity': 'CATALOG',
  'id': bomId,
  'type': 'production.bom',
  'from': {
    'version': 1,
    'user': {'id': orgId, 'name': 'Система'},
    'changedAt': '2026-11-05T17:32:03.459Z',
    'action': 'CREATE',
  },
  'to': {
    'version': 2,
    'user': {'id': orgId, 'name': 'Система'},
    'changedAt': '2026-11-05T17:32:03.463Z',
    'action': 'SAVE',
  },
  'deletionMark': null,
  'fields': <Object?>[],
  'tables': [
    {
      'table': 'materials',
      'label': 'Матеріали',
      'added': 1,
      'removed': 0,
      'changed': 1,
      'rows': [
        {
          'change': 'changed',
          'before': 1,
          'after': 1,
          'fields': [
            {
              'path': 'qty',
              'label': 'Норма',
              'before': '0.600',
              'after': '0.650',
              'beforeText': '0,6',
              'afterText': '0,65',
            },
          ],
        },
        {
          'change': 'added',
          'after': 2,
          'values': [
            {'label': 'Матеріал', 'text': 'Дріжджі'},
            {'label': 'Норма', 'text': '0,01'},
          ],
        },
      ],
    },
  ],
  'unchanged': false,
};
