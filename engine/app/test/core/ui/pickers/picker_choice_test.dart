import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';

import '../../../harness_core/harness.dart';
import '../../../support/choice_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import 'pickers_harness.dart';

ChoiceRequest _contractChoice(String? cp, String? cpName) => (
  form: ChoiceForm.document('trade.purchase_receipt'),
  field: 'contract',
  table: null,
  org: orgId,
  date: '2026-03-15',
  values: {'counterparty': cp, r'counterparty$': cpName},
  row: null,
);

FakeRpc _rpc() {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [...catalogTypes, contractType])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null);
  rpc.on('catalog.list', contractChoiceList(rpc.handlerOf('catalog.list')!));
  return rpc;
}

/// Hosts a button that runs [open] and presses it; the result lands in
/// [result].
Future<PickerDialogHarness> _host(
  WidgetTester tester,
  FakeRpc rpc,
  Future<Object?> Function(BuildContext) open,
  List<Object?> result, {
  Size size = const Size(1600, 1000),
}) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
      ],
      child: MaterialApp(
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        supportedLocales: const [Locale('uk', 'UA')],
        locale: const Locale('uk', 'UA'),
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              key: const Key('open'),
              onPressed: () async => result.add(await open(context)),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    ),
  );
  final screen = ScreenHarness(tester);
  await screen.button(const Key('open')).tap();
  return screen.picker;
}

void main() {
  testWidgets(
    'catalog picker sends choice and shows the applied conditions as chips',
    (tester) async {
      final rpc = _rpc();
      final result = <Object?>[];
      final picker = await _host(
        tester,
        rpc,
        (context) => pickCatalogItem(
          context,
          type: 'contract',
          org: orgId,
          choice: _contractChoice(officeId, 'ТОВ «Офіс-Центр»'),
        ),
        result,
      );
      final sent = rpc.lastParams('catalog.list');
      expect(sent['type'], 'contract');
      expect(asJsonMap(sent['choice'])['field'], 'contract');
      expect(
        asJsonMap(asJsonMap(sent['choice'])['values'])['counterparty'],
        officeId,
      );
      expect(sent.containsKey('choiceAll'), isFalse);

      // Only the purchase contract of «Офіс-Центр» of this organization.
      expect(picker, showsText('Договір поставки № 1'));
      expect(picker, hidesText('Договір продажу № 2'));
      expect(picker, hidesText('Договір поставки № 3'));
      expect(picker, hidesText('Договір поставки № 4'));

      expect(picker, showsText('Відбір:'));
      expect(picker, showsText('Організація = ТОВ «Приклад Трейд»'));
      expect(picker, showsText('Контрагент = ТОВ «Офіс-Центр»'));
      expect(picker, showsText('Вид = З постачальником або Інший'));
      // Strict conditions only: «Показати всі» is not offered.
      expect(picker.showAllFlag, isNotShown);

      // Same columns as the catalog list: the attributes after code and name
      // (without the organization of an orgScoped catalog).
      expect(picker, showsText('Контрагент'));
      expect(picker, showsText('Вид'));
      expect(picker, hidesText('Організація'));

      await picker.chooseSelected();
      expect((result.single! as CatalogItem).id, contractOfficePurchaseId);
    },
  );

  testWidgets('empty list under strict conditions explains the filter', (
    tester,
  ) async {
    final rpc = _rpc();
    rpc.on(
      'catalog.list',
      (p) => {
        'items': const <JsonMap>[],
        'total': 0,
        'applied': contractApplied('Saigon Coffee'),
      },
    );
    final picker = await _host(
      tester,
      rpc,
      (context) => pickCatalogItem(
        context,
        type: 'contract',
        org: orgId,
        choice: _contractChoice('x', 'Saigon Coffee'),
      ),
      [],
    );
    expect(
      picker,
      showsTextContaining(
        'Немає елементів довідника «Договори», що відповідають відбору.',
      ),
    );
    expect(picker, showsTextContaining('перевірте їх'));
  });

  // An empty catalog of the organization («Графіки роботи» in a new database),
  // where only the organization narrows the list, has no items yet: the picker
  // offers to create one and must not say «Відбір задають заповнені поля форми
  // — перевірте їх».
  testWidgets('empty list under the organization only says there are no '
      'items yet, not «перевірте поля»', (tester) async {
    final rpc = _rpc();
    rpc.on(
      'catalog.list',
      (p) => {
        'items': const <JsonMap>[],
        'total': 0,
        'applied': [contractApplied(null).first],
      },
    );
    final picker = await _host(
      tester,
      rpc,
      (context) => pickCatalogItem(
        context,
        type: 'contract',
        org: orgId,
        choice: _contractChoice('x', 'Saigon Coffee'),
      ),
      [],
    );
    expect(
      picker,
      showsTextContaining(
        'Немає елементів довідника «Договори» організації '
        '«ТОВ «Приклад Трейд»».',
      ),
    );
    // Nothing can be created in this picker, so it says nothing about creating.
    expect(picker, hidesTextContaining('Створіть'));

    expect(picker, hidesTextContaining('перевірте їх'));
  });

  testWidgets('soft conditions: «Показати всі» and Alt+A send choiceAll', (
    tester,
  ) async {
    final rpc = _rpc();
    rpc.on('catalog.list', (p) {
      final all = p['choiceAll'] == true;
      return {
        'items': [if (!all) counterparties.first else ...counterparties],
        'total': all ? 2 : 1,
        'applied': [
          {
            'param': r'$org',
            'label': 'Організація',
            'value': 'ТОВ «Приклад Трейд»',
          },
          if (!all)
            {
              'param': '@employedIn',
              'label': 'Працює в місяці',
              'value': 'березень 2026',
              'strict': false,
            },
        ],
        'relaxed': all,
      };
    });
    final picker = await _host(
      tester,
      rpc,
      (context) => pickCatalogItem(
        context,
        type: 'counterparty',
        choice: (
          form: ChoiceForm.document('payroll.accrual'),
          field: 'employee',
          table: 'rows',
          org: orgId,
          date: '2026-03-31',
          values: const {'period': '2026-03'},
          row: const {},
        ),
      ),
      [],
    );
    expect(picker, showsText('Працює в місяці = березень 2026'));
    expect(picker.showAllFlag, isShown);
    expect(picker, showsText('ТОВ «Альфа»'));

    await picker.toggleShowAll();
    expect(rpc.lastParams('catalog.list')['choiceAll'], isTrue);
    expect(
      asJsonMap(rpc.lastParams('catalog.list')['choice'])['table'],
      'rows',
    );
    // The soft chip is gone, the switch stays to turn the filter back on.
    expect(picker, hidesText('Працює в місяці = березень 2026'));
    expect(picker.showAllFlag, isShown);

    // Alt+A (also with the Ukrainian layout: physical key A) toggles back.
    await picker.keys.alt(LogicalKeyboardKey.keyA);
    expect(rpc.lastParams('catalog.list').containsKey('choiceAll'), isFalse);
    expect(picker, showsText('Працює в місяці = березень 2026'));
  });

  testWidgets('a list larger than one answer sorts on the server by '
      '«Назва»', (tester) async {
    final rpc = _rpc();
    // The server has more rows than it sent: the order must come from it.
    rpc.on('catalog.list', (p) => {'items': items, 'total': 500});
    final picker = await _host(
      tester,
      rpc,
      (context) => pickCatalogItem(context, type: 'item'),
      [],
    );
    expect(rpc.lastParams('catalog.list').containsKey('orderBy'), isFalse);
    await picker.table.sortBy('Назва');
    expect(rpc.lastParams('catalog.list')['orderBy'], 'name');
    expect(rpc.lastParams('catalog.list')['ascending'], isTrue);
    await picker.table.sortBy('Назва');
    expect(rpc.lastParams('catalog.list')['orderBy'], 'name');
    expect(rpc.lastParams('catalog.list')['ascending'], isFalse);
  });

  testWidgets('a complete list sorts in the table by any column, without '
      'a request', (tester) async {
    final rpc = _rpc();
    rpc.on(
      'catalog.list',
      (p) => page([
        {
          ...items[0],
          'data': {'kind': 'GOODS'},
        },
        {
          ...items[1],
          'data': {'kind': 'SERVICE'},
        },
      ]),
    );
    final picker = await _host(
      tester,
      rpc,
      (context) => pickCatalogItem(context, type: 'item'),
      [],
    );
    final calls = rpc.calls.where((c) => c.method == 'catalog.list').length;
    // «Вид» is an enum: the server cannot sort by it, the table can.
    await picker.table.sortBy('Вид');
    expect(rpc.calls.where((c) => c.method == 'catalog.list').length, calls);
    // Ascending by the shown text: «Послуга» before «Товар».
    expect(picker.table.isAbove('Послуга', 'Товар'), isTrue);
  });

  testWidgets('the columns are the summary fields of the model, filled or '
      'not', (tester) async {
    final rpc = _rpc();
    rpc.on(
      'catalog.list',
      (p) => page([
        for (final i in items)
          {
            ...i,
            'data': {'kind': 'GOODS'},
          },
      ]),
    );
    final picker = await _host(
      tester,
      rpc,
      (context) => pickCatalogItem(context, type: 'item'),
      [],
    );
    expect(picker, showsText('Вид'));
    expect(picker, showsText('Ціна'));
  });

  test('a wire month or date in a chip reads as typed', () {
    const month = ChoiceApplied(
      param: '@employedIn',
      label: 'Працював у місяці',
      value: '2025-03',
      strict: false,
    );
    expect(month.display, 'Працював у місяці = березень 2025');
    const date = ChoiceApplied(
      param: '@employedOn',
      label: 'Працює на дату',
      value: '2025-03-10',
      strict: true,
    );
    expect(date.display, 'Працює на дату = 10.03.2025');
  });

  testWidgets('the dialog takes 85 % of the window height (З-5)', (
    tester,
  ) async {
    final picker = await _host(
      tester,
      _rpc(),
      (context) => pickCatalogItem(context, type: 'item'),
      [],
      size: const Size(1920, 1080),
    );
    final dialog = picker.frameRect.size;
    expect(dialog.height, closeTo(1080 * 0.85, 1));
    expect(dialog.width, 1100);
  });

  testWidgets('a parent account with selectable: false cannot be chosen', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('meta.accounts', [
        {'code': '36', 'name': 'Розрахунки з покупцями', 'selectable': false},
        {
          'code': '361',
          'name': 'Розрахунки з вітчизняними покупцями',
          'parentCode': '36',
        },
      ]);
    final result = <Object?>[];
    final picker = await _host(
      tester,
      rpc,
      (context) => pickAccount(
        context,
        choice: (
          form: ChoiceForm.document('manual_operation'),
          field: 'dr',
          table: 'entries',
          org: orgId,
          date: '2026-03-15',
          values: const {},
          row: const {},
        ),
      ),
      result,
    );
    expect(rpc.lastParams('meta.accounts')['choice'], isNotNull);
    // The cursor starts on the first account that can be chosen.
    await picker.keys.send(LogicalKeyboardKey.arrowUp);
    await picker.keys.send(LogicalKeyboardKey.enter);
    await picker.settle();
    expect(result, isEmpty);
    expect(picker.screen, showsTextContaining('Рахунок 36 не можна обрати'));
    await picker.keys.send(LogicalKeyboardKey.arrowDown);
    await picker.keys.send(LogicalKeyboardKey.enter);
    await picker.settle();
    expect((result.single! as AccountMeta).code, '361');
  });

  testWidgets('typed «362» + Enter takes 362, not the parent listed first', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('meta.subcontoKinds', [
        {'code': 'counterparty', 'label': 'Контрагенти'},
        {'code': 'contract', 'label': 'Договори'},
      ])
      ..onValue('meta.accounts', [
        {
          'code': '36',
          'name': 'Розрахунки з покупцями',
          'kind': 'AP',
          'selectable': false,
        },
        {
          'code': '361',
          'name': 'Розрахунки з вітчизняними покупцями',
          'kind': 'AP',
          'parentCode': '36',
          'subconto': ['counterparty', 'contract'],
        },
        {
          'code': '362',
          'name': 'Розрахунки з іноземними покупцями',
          'kind': 'AP',
          'parentCode': '36',
        },
      ]);
    final result = <Object?>[];
    final picker = await _host(
      tester,
      rpc,
      (context) => pickAccount(context, initialSearch: '362'),
      result,
    );
    // Names of the subconto kinds and a Cyrillic kind, not the codes.
    expect(picker, showsText('Контрагенти, Договори'));
    expect(picker, showsText('АП', times: null));
    await picker.chooseSelected();
    expect((result.single! as AccountMeta).code, '362');
  });

  testWidgets('FieldEditor evaluates choice when the picker opens', (
    tester,
  ) async {
    final rpc = _rpc();
    final values = <String, Object?>{'counterparty': null};
    var builds = 0;
    final changes = <Object?>[];
    await initializeDateFormatting('uk_UA');
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          rpcProvider.overrideWithValue(rpc),
          keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 500,
              child: FieldEditor(
                meta: FieldMeta.fromJson(purchaseContractField),
                value: null,
                org: orgId,
                choice: () {
                  builds++;
                  return (
                    form: ChoiceForm.document('trade.purchase_receipt'),
                    field: 'contract',
                    table: null,
                    org: orgId,
                    date: '2026-03-15',
                    values: Map.of(values),
                    row: null,
                  );
                },
                onChanged: (v, r, {required commit}) => changes.add(v),
              ),
            ),
          ),
        ),
      ),
    );
    expect(builds, 0);
    // The form value changes after the editor was built.
    values['counterparty'] = sweetId;
    final screen = ScreenHarness(tester);
    // F4: the full picker (a click opens the list under the field).
    await screen.field('contract').openPicker();
    expect(builds, 1);
    expect(
      asJsonMap(
        asJsonMap(rpc.lastParams('catalog.list')['choice'])['values'],
      )['counterparty'],
      sweetId,
    );
    expect(screen.catalogPicker, showsText('Договір поставки № 3'));
    await screen.catalogPicker.chooseSelected();
    expect(changes, [contractSweetPurchaseId]);
  });
}
