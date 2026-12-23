// JSON fixtures of a composite field (an address) in the form of the server
// contract: `kind: COMPOSITE`, `parts`, `semantic: ADDRESS`. The value is an
// object of the parts with the read-only `presentation`, or an old line of
// text. The parts are a subset of the recommended `Address`; the server
// supplies them. The addresses are made up.
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/meta.dart';

import 'fake_rpc.dart';
import 'fixtures.dart';

/// The field «Адреса» as the server describes it.
const JsonMap addressFieldJson = {
  'name': 'address',
  'label': 'Адреса',
  'kind': 'COMPOSITE',
  'semantic': 'ADDRESS',
  'parts': [
    {
      'name': 'postalCode',
      'label': 'Індекс',
      'kind': 'STRING',
      'constraints': {'maxLength': 5, 'pattern': r'^\d{5}$'},
    },
    {'name': 'region', 'label': 'Область', 'kind': 'STRING'},
    {'name': 'locality', 'label': 'Населений пункт', 'kind': 'STRING'},
    {'name': 'street', 'label': 'Вулиця', 'kind': 'STRING'},
    {'name': 'building', 'label': 'Будинок', 'kind': 'STRING'},
    {'name': 'premises', 'label': 'Квартира / офіс', 'kind': 'STRING'},
  ],
};

final addressField = FieldMeta.fromJson(addressFieldJson);

final requiredAddressField = FieldMeta.fromJson({
  ...addressFieldJson,
  'required': true,
});

/// The text the server wrote [writtenAddress] as.
const writtenAddressText = '01001, м. Київ, вул. Хрещатик, буд. 1';

/// A value the server wrote: the parts and their presentation.
const JsonMap writtenAddress = {
  'postalCode': '01001',
  'region': 'м. Київ',
  'locality': 'Київ',
  'street': 'вул. Хрещатик',
  'building': '1',
  'presentation': writtenAddressText,
};

/// A value written before the field had parts: one line of text.
const oldAddressLine = 'м. Київ, вул. Січових Стрільців, 10, оф. 3';

/// [catalogTypes] with «Адреса» of the counterparty a composite field.
List<JsonMap> catalogTypesWithAddress() => [
  for (final t in catalogTypes)
    if (t['code'] == 'counterparty')
      {
        ...t,
        'fields': [
          for (final f in asJsonList(t['fields']))
            if (asJsonMap(f)['name'] == 'address') addressFieldJson else f,
        ],
      }
    else
      t,
];

/// [standardRpc] whose counterparty «ТОВ «Альфа»» has the address [address] (an
/// object of the parts or an old line). `catalog.save` writes the value as the
/// server would: the parts get their presentation, joined with «, »; an old
/// line is kept as received.
FakeRpc compositeRpc({Object? address}) {
  final alpha = {
    ...counterparties.first,
    'data': {...asJsonMap(counterparties.first['data']), 'address': ?address},
  };
  return standardRpc()
    ..onValue('meta.catalogTypes', catalogTypesWithAddress())
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on('catalog.get', (_) => alpha)
    ..on('catalog.save', (p) {
      final item = asJsonMap(p['item']);
      final data = asJsonMap(item['data']);
      final written = switch (data['address']) {
        final Map<String, Object?> parts => {
          ...parts,
          'presentation': [
            for (final part in asJsonList(addressFieldJson['parts']))
              if (parts[asJsonMap(part)['name']] case final String v) v,
          ].join(', '),
        },
        final other => other,
      };
      return {
        ...item,
        'data': {...data, 'address': written},
        'isGroup': false,
        'parent': null,
        'deletionMark': false,
      };
    });
}
