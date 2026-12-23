// Tests that a reference field shows its value by its catalog's presentation
// (`CatalogTypeMeta.presentation`, «{code} {name}»: КВЕД, ДПІ, валюти, коди
// табеля): in the list under the field, in the choice and for a value that the
// server presents by name only («Виробництво інших меблів» instead of «31.09
// Виробництво інших меблів»).
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import 'field_editor_harness.dart';

typedef Change = ({Object? value, String? repr});

const _currency = FieldMeta(
  name: 'currency',
  label: 'Валюта',
  kind: FieldKind.ref,
  refType: 'currency',
);

const _counterparty = FieldMeta(
  name: 'counterparty',
  label: 'Контрагент',
  kind: FieldKind.ref,
  refType: 'counterparty',
);

final _currencies = <JsonMap>[
  {'id': 'uah', 'code': 'UAH', 'name': 'Гривня', 'data': <String, Object?>{}},
  {
    'id': 'usd',
    'code': 'USD',
    'name': 'Долар США',
    'data': <String, Object?>{},
  },
];

FakeRpc _rpc() {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      {
        'code': 'currency',
        'label': 'Валюта',
        'labelPlural': 'Валюти',
        'creatable': false,
        'presentation': '{code} {name}',
        'searchBy': ['code', 'name'],
        'fields': const <Object?>[],
      },
    ]);
  final list = rpc.handlerOf('catalog.list');
  rpc
    ..on('catalog.list', (p) {
      if (p['type'] != 'currency') return list!(p);
      final search = (p['search'] as String?)?.toLowerCase() ?? '';
      return page([
        for (final c in _currencies)
          if ('${c['code']} ${c['name']}'.toLowerCase().contains(search)) c,
      ]);
    })
    ..on(
      'catalog.get',
      (p) => _currencies.firstWhere((c) => c['id'] == p['id']),
    );
  return rpc;
}

Future<(List<Change>, FieldHostHarness, FakeRpc)> _pump(
  WidgetTester tester,
  FieldMeta meta, {
  Object? value,
  String? repr,
}) async {
  await initializeDateFormatting('uk_UA');
  final rpc = _rpc();
  final changes = <Change>[];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [rpcProvider.overrideWithValue(rpc)],
      child: MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              SizedBox(
                width: 400,
                child: FieldEditor(
                  meta: meta,
                  value: value,
                  repr: repr,
                  onChanged: (v, r, {required commit}) =>
                      changes.add((value: v, repr: r)),
                ),
              ),
              const TextField(key: Key('other')),
            ],
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (changes, FieldHostHarness(tester), rpc);
}

void main() {
  testWidgets('a value the server represents by its name shows with the '
      'code of its catalog\'s presentation', (tester) async {
    final (_, host, _) = await _pump(
      tester,
      _currency,
      value: 'uah',
      repr: 'Гривня',
    );
    expect(host.editor.text, 'UAH Гривня');
  });

  testWidgets('the list under the field and the choice show «{code} {name}»', (
    tester,
  ) async {
    final (changes, host, _) = await _pump(tester, _currency);
    await host.editor.focus();
    await host.keys.typeText('дол');
    await host.awaitRefSuggest();
    expect(host.refSuggest('currency').rows, ['USD Долар США']);
    await host.keys.enter();
    expect(changes.last, (value: 'usd', repr: 'USD Долар США'));
  });

  testWidgets('a catalog shown by its name reads no item', (tester) async {
    final (_, host, rpc) = await _pump(
      tester,
      _counterparty,
      value: alphaId,
      repr: 'ТОВ «Альфа»',
    );
    expect(host.editor.text, 'ТОВ «Альфа»');
    expect(rpc.count('catalog.get'), 0);
  });

  test('the template takes the code, the name and the data fields', () {
    final item = CatalogItem.fromJson({
      'id': 'k',
      'code': '31.09',
      'name': 'Виробництво інших меблів',
      'data': {'edrpou': '12345678'},
    });
    expect(item.presentedBy('{code} {name}'), '31.09 Виробництво інших меблів');
    expect(
      item.presentedBy('{name} ({edrpou})'),
      'Виробництво інших меблів (12345678)',
    );
    expect(item.presentedBy(null), 'Виробництво інших меблів');
    expect(item.presentedBy('{name}'), 'Виробництво інших меблів');
  });
}
