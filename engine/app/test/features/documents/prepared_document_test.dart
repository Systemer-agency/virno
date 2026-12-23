// Proves that a form with an initial body can always be saved, or says what it
// did not take. For every type of document of the real metadata
// (`test/support/meta/document_types.json`, `meta.documentTypes` of the demo
// build) and every catalog of the fixtures, it builds a body with extra keys at
// every level (the top, the header (`data`), a table part, a row, a value
// nested in a value) and with names beside the values (`<field>$`). What the
// client sends is never rejected by the rule `UNKNOWN_FIELD` of `doc.save` /
// `catalog.save` (`test/support/unknown_fields.dart`), every extra key is named
// in what is not taken, and no name of the body goes anywhere.
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/catalogs/catalog_item_page/catalog_item_data.dart';
import 'package:oblik/features/documents/prepared_document.dart';

import '../../support/fixtures.dart';
import '../../support/fixtures_composite.dart';
import '../../support/support_dir.dart';
import '../../support/unknown_fields.dart';

/// An extra key that no metadata has.
String _extra(Random r) => 'zzExtra${r.nextInt(1000)}';

/// A value of [f] as a body may bring it: in its own shape, in a wrong shape
/// (an object or a list where one value is expected) and, for a composite
/// value, its parts with a `presentation` from the body, a name `<part>$` and a
/// part that the field does not have (put in [extras]).
Object? _value(Random r, FieldMeta f, List<String> extras) {
  if (f.kind == FieldKind.composite) {
    return switch (r.nextInt(4)) {
      0 => 'одним рядком',
      1 => ['у списку'],
      _ => {
        for (final p in f.parts) p.name: _value(r, p, extras),
        'presentation': 'Підмінене представлення',
        for (final p in f.parts) '${p.name}\$': 'Підмінена назва',
        (extras..add(_extra(r))).last: 'невідома частина',
      },
    };
  }
  return switch (r.nextInt(5)) {
    0 => 'x${r.nextInt(100)}',
    1 => r.nextInt(1000),
    2 => {'text': 'вкладене', _extra(r): true},
    3 => ['у списку'],
    _ => null,
  };
}

JsonMap _row(Random r, List<FieldMeta> fields, List<String> extras) => {
  for (final f in fields) f.name: _value(r, f, extras),
  for (final f in fields) '${f.name}\$': 'Підмінена назва',
  (extras..add(_extra(r))).last: 'зайве',
};

/// No key with `$` and no `presentation` of the body at any depth of [v].
bool _noShownText(Object? v) => switch (v) {
  final Map<Object?, Object?> m =>
    m.keys.every((k) => !'$k'.contains(r'$') && k != 'presentation') &&
        m.values.every(_noShownText),
  final List<Object?> l => l.every(_noShownText),
  _ => true,
};

void main() {
  final docTypes = [
    for (final j in asJsonList(
      jsonDecode(
        File('$supportDir/meta/document_types.json').readAsStringSync(),
      ),
    ))
      DocumentTypeMeta.fromJson(asJsonMap(j)),
  ];

  test('a document of every type: nothing the type has not is sent, every '
      'extra key is named, no name of the body is sent', () {
    expect(docTypes.length, greaterThan(30));
    final r = Random(4);
    for (final meta in docTypes) {
      for (var round = 0; round < 5; round++) {
        final extras = <String>[];
        final body = <String, Object?>{
          'type': meta.code,
          (extras..add(_extra(r))).last: 1,
          'header': {
            ..._row(r, meta.fields, extras),
            // The requisites belong at the top of the body, not in the header.
            'number': 'HDR-1',
            'comment': 'у шапці',
          },
          'tables': {
            for (final t in meta.tables)
              t.name: [for (var i = 0; i < 2; i++) _row(r, t.fields, extras)],
            (extras..add(_extra(r))).last: [
              {'a': 1},
            ],
          },
        };
        extras.addAll(['number', 'comment']);
        final parts = preparedDocumentParts(meta, body);
        final sent = {'header': parts.header, 'tables': parts.tables};
        expect(unknownDocumentFields(meta, sent), isEmpty, reason: meta.code);
        for (final e in extras) {
          expect(
            parts.notAccepted.any((l) => l.contains('«$e»')),
            isTrue,
            reason: '${meta.code}: $e',
          );
        }
        expect(_noShownText(sent), isTrue, reason: meta.code);
      }
    }
  });

  test('an item of every catalog (with a composite address): the same, also '
      'inside a composite value', () {
    final r = Random(5);
    final types = catalogTypesWithAddress();
    expect(
      types.any(
        (t) =>
            asJsonList(t['fields'])
                .any((f) => asJsonMap(f)['kind'] == 'COMPOSITE'),
      ),
      isTrue,
    );
    for (final j in types) {
      final meta = CatalogTypeMeta.fromJson(j);
      for (var round = 0; round < 5; round++) {
        final extras = <String>[];
        final body = <String, Object?>{
          'name': 'Назва',
          (extras..add(_extra(r))).last: 1,
          'data': {
            ..._row(r, meta.fields, extras),
            for (final t in meta.tables)
              t.name: [for (var i = 0; i < 2; i++) _row(r, t.fields, extras)],
          },
        };
        final parts = preparedCatalogParts(meta, body);
        expect(
          unknownCatalogFields(meta, {'data': parts.data}),
          isEmpty,
          reason: meta.code,
        );
        for (final e in extras) {
          expect(
            parts.notAccepted.any((l) => l.contains('«$e»')),
            isTrue,
            reason: '${meta.code}: $e',
          );
        }
        expect(_noShownText(parts.data), isTrue, reason: meta.code);
      }
    }
  });

  // The fake server of the tests rejects what the live one does. Nine bodies
  // were sent to the live `catalog.save` / `doc.save` with `dryRun` (database
  // demo_trade), and the fake rejects or accepts each the same way.
  test(
    'the fake rule refuses what the live server refused, at every level',
    () {
      final counterparty = CatalogTypeMeta.fromJson(
        catalogTypesWithAddress().firstWhere(
          (t) => t['code'] == 'counterparty',
        ),
      );
      List<String> card(JsonMap data) =>
          unknownCatalogFields(counterparty, {'data': data});
      // refused live
      expect(
        card({
          'address': {'locality': 'Київ', 'zz': 'x'},
        }),
        ['/data/address/zz'],
      );
      expect(
        card({
          'address': {
            'locality': {'x': 1},
          },
        }),
        ['/data/address/locality'],
      );
      expect(
        card({
          'iban': {'a': 1},
        }),
        ['/data/iban'],
      );
      expect(
        card({
          'address': ['Київ'],
        }),
        ['/data/address'],
      );
      // passed live
      expect(
        card({
          'address': {
            'locality': 'Київ',
            'presentation': 'м. Львів',
            r'street$': 'вул. Фальшива',
          },
        }),
        isEmpty,
      );
      expect(card({'address': 'м. Київ, вул. Хрещатик, 1'}), isEmpty);
      expect(card({r'zz$': 'text'}), isEmpty);
      // documents: a row field and a header field of a wrong shape
      final invoice = salesInvoiceType;
      expect(
        unknownDocumentFields(invoice, {
          'header': {
            'vatMode': {'x': 1},
          },
          'tables': {
            'goods': [
              {
                'qty': {'a': 1},
              },
            ],
          },
        }),
        ['/header/vatMode', '/tables/goods/0/qty'],
      );
    },
  );
}
