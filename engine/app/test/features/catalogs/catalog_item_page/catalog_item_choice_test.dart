import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/change_poller.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/features/catalogs/catalog_item_page/catalog_item_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/choice_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';

const _employeeId = '0192f000-0000-7000-8000-000000000301';

final _employeeType = <String, Object?>{
  'code': 'employee',
  'label': 'Працівник',
  'labelPlural': 'Працівники',
  'orgScoped': true,
  'fields': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
      'required': true,
    },
    {
      'name': 'division',
      'label': 'Підрозділ',
      'kind': 'REF',
      'refType': 'division',
      'choice': [
        {'param': r'$org', 'context': 'org', 'implicit': true},
      ],
    },
  ],
};

FakeRpc _rpc() {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      contractType,
      divisionType,
      _employeeType,
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on('catalog.get', (p) {
      final id = p['id'];
      if (id == _employeeId) {
        return {
          'id': _employeeId,
          'code': 'П-001',
          'name': 'Іваненко Іван',
          'isGroup': false,
          'parent': null,
          'deletionMark': false,
          'data': {
            'org': org2Id,
            r'org$': 'ФОП Петренко',
            'division': divisionOtherOrgId,
            r'division$': 'Цех ФОП',
          },
        };
      }
      return contracts.firstWhere((c) => c['id'] == id);
    });
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'division') {
      final rows = [
        for (final d in divisions)
          if (p['org'] == null || asJsonMap(d['data'])['org'] == p['org']) d,
      ];
      return page(rows);
    }
    return contractChoiceList(base)(p);
  });
  return rpc;
}

/// Pumps the form of catalog [type] (item [id]) once the metadata is loaded.
Future<CatalogItemHarness> _pump(
  WidgetTester tester,
  FakeRpc rpc,
  String type, {
  String? id,
}) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = const Size(1600, 1000);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final container = ProviderContainer(
    overrides: [
      rpcProvider.overrideWithValue(rpc),
      keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
      // The container outlives the test body, so this poller never starts and
      // leaves no timer behind (pumpApp disposes its own).
      changePollerProvider.overrideWith((ref) => ChangePoller(rpc: rpc)),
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

void main() {
  testWidgets(
    'the picker of an orgScoped item is scoped by the item\'s organization',
    (tester) async {
      final rpc = _rpc();
      final card = await _pump(tester, rpc, 'employee', id: _employeeId);
      final division = card.field('division');
      expect(division.text, 'Цех ФОП');
      expect(card.screen, showsText('Цех ФОП'));
      // F4: the picker (a click opens the list under the field).
      await division.openPicker();
      final sent = rpc.lastParams('catalog.list');
      expect(sent['type'], 'division');
      // The employee belongs to «ФОП Петренко», not to the active org.
      expect(sent['org'], org2Id);
      final choice = asJsonMap(sent['choice']);
      expect(choice['form'], 'catalog:employee');
      expect(choice['field'], 'division');
      expect(choice['org'], org2Id);
      expect(asJsonMap(choice['values'])['org'], org2Id);
      final picker = card.screen.picker;
      expect(picker, isShown);
      expect(picker, hidesText('Основний цех'));
    },
  );

  testWidgets(
    'a committed change calls choice.links.calculate and applies its changes',
    (tester) async {
      final rpc = _rpc()
        ..on('choice.links.calculate', (p) {
          expect(p['form'], 'catalog:contract');
          expect(p['changed'], ['kind']);
          expect(p.containsKey('field'), isFalse);
          return {
            'changes': [
              {'path': 'counterparty', 'value': null},
            ],
            'notices': [
              {
                'field': 'counterparty',
                'message':
                    'Поле «Контрагент» очищено: не підходить до виду договору',
              },
            ],
          };
        });
      final card = await _pump(
        tester,
        rpc,
        'contract',
        id: contractOfficeSaleId,
      );
      final screen = card.screen;
      expect(card.field('counterparty').text, 'ТОВ «Офіс-Центр»');
      expect(screen, showsText('ТОВ «Офіс-Центр»'));
      // «Примітка» is shown only for kind = other; the service field never.
      expect(screen, hidesText('Примітка'));
      expect(screen, hidesText('Службове'));

      final kind = card.field('kind');
      expect(kind.text, 'З покупцем');
      await kind.choose('Інший');

      expect(rpc.count('choice.links.calculate'), 1);
      expect(screen, hidesText('ТОВ «Офіс-Центр»'));
      expect(
        screen,
        showsText('Поле «Контрагент» очищено: не підходить до виду договору'),
      );
      expect(screen, showsText('Примітка'));

      // The cleared required field blocks saving until it is chosen again.
      await card.saveFromMenu();
      expect(rpc.count('catalog.save'), 0);
      expect(screen, showsText('Не заповнено поле «Контрагент»', times: null));
    },
  );

  testWidgets(
    'the links send the id of a stored item and put their field states over the card: the name read-only while its source is filled, a computed field filled before the save',
    (tester) async {
      const hint = 'Заповнюється з картки «Фізична особа» і змінюється в ній';
      var readOnly = true;
      final rpc = _rpc()
        ..on('choice.links.calculate', (p) {
          expect(p['id'], contractOfficeSaleId);
          return {
            'changes': [
              {'path': 'name', 'value': 'Договір з покупцем'},
            ],
            'notices': <Object?>[],
            'fieldStates': {
              'name': readOnly
                  ? {'readOnly': true, 'hint': hint}
                  : {'readOnly': false},
            },
          };
        });
      final card = await _pump(
        tester,
        rpc,
        'contract',
        id: contractOfficeSaleId,
      );
      expect(card.name.isReadOnly, isFalse);

      await card.field('kind').choose('Інший');
      expect(rpc.count('choice.links.calculate'), 1);
      expect(card.name.text, 'Договір з покупцем');
      expect(card.name.isReadOnly, isTrue);
      expect(card.name.stateHint, hint);

      // The source cleared: the name is typed again.
      readOnly = false;
      await card.field('kind').choose('З постачальником');
      expect(rpc.count('choice.links.calculate'), 2);
      expect(card.name.isReadOnly, isFalse);
    },
  );

  testWidgets(
    'a stored card whose name the server keeps read-only shows it so and starts the keyboard in the first editable field',
    (tester) async {
      final rpc = _rpc();
      final base = rpc.handlerOf('catalog.get')!;
      rpc.on('catalog.get', (p) {
        final item = asJsonMap(base(p));
        if (p['id'] != _employeeId) return item;
        return {
          ...item,
          'fieldStates': {
            'name': {
              'readOnly': true,
              'hint':
                  'Заповнюється з картки «Фізична особа» і змінюється в ній',
            },
          },
        };
      });
      final card = await _pump(tester, rpc, 'employee', id: _employeeId);
      expect(card.name.isReadOnly, isTrue);
      expect(card.name.text, 'Іваненко Іван');
      expect(card.screen.focusedFieldName, isNot('name'));
    },
  );

  testWidgets(
    'an older server without choice.links.calculate is asked only once',
    (tester) async {
      final rpc = _rpc();
      final card = await _pump(
        tester,
        rpc,
        'contract',
        id: contractOfficeSaleId,
      );
      final kind = card.field('kind');
      await kind.choose('Інший');
      await kind.choose('З постачальником');
      expect(rpc.count('choice.links.calculate'), 1);
      // Nothing was lost: the form keeps the user's value.
      expect(card.field('counterparty').text, 'ТОВ «Офіс-Центр»');
      expect(card.screen, showsText('ТОВ «Офіс-Центр»'));
    },
  );

  test('applyChoiceChanges: data fields, table rows and representations', () {
    final data = applyChoiceChanges(
      {
        'division': 'd1',
        r'division$': 'Цех 1',
        'kind': 'MAIN',
        'materials': [
          {'item': 'i1', r'item$': 'Борошно'},
        ],
      },
      const [
        ChoiceChange(path: 'data.division', value: null),
        ChoiceChange(path: 'kind', value: 'AUXILIARY'),
        ChoiceChange(path: 'materials[0].item', value: 'i2', repr: 'Цукор'),
        ChoiceChange(path: 'materials[5].item', value: 'i3'),
      ],
    );
    expect(data['division'], isNull);
    expect(data[r'division$'], isNull);
    expect(data['kind'], 'AUXILIARY');
    expect(data.containsKey(r'kind$'), isFalse);
    final row = asJsonMap(asJsonList(data['materials']).single);
    expect(row['item'], 'i2');
    expect(row[r'item$'], 'Цукор');
  });
}
