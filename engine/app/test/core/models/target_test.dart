// The API target in the client («Ціль і форма з готовим вмістом»): every kind
// of the server's `Target` schema (docs/api/openrpc.json) has its class and its
// screen, the link `t` reads as the server writes it, and whatever is not a
// target says why.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/models/target.dart';
import 'package:oblik/shell/target_place.dart';

/// The API description that the server publishes (`ledgerd api-docs`).
JsonMap _openRpc() =>
    asJsonMap(jsonDecode(File('../docs/api/openrpc.json').readAsStringSync()));

/// The variants of the `Target` schema, by kind.
Map<String, JsonMap> _schemaKinds() {
  final schemas = asJsonMap(asJsonMap(_openRpc()['components'])['schemas']);
  final target = asJsonMap(schemas['Target']);
  return {
    for (final v in asJsonList(target['oneOf']))
      asJsonMap(asJsonMap(asJsonMap(v)['properties'])['kind'])['const']
          as String: asJsonMap(
        v,
      ),
  };
}

/// A value of a variant's property [p] that the schema accepts.
Object? _sample(String name, JsonMap p) {
  final ref =
      p[r'$ref'] ?? asJsonList(p['allOf']).map(asJsonMap).firstOrNull?[r'$ref'];
  if (ref is String && ref.endsWith('/Id')) {
    return '0192f000-0000-7000-8000-00000000abcd';
  }
  if (ref is String && ref.endsWith('/Period')) return '2026-10';
  if (ref is String && ref.endsWith('/Date')) return '2026-10-31';
  if (ref is String) return 'counterparty';
  if (p['enum'] case final List<Object?> values) return values.first;
  return switch (p['type']) {
    'boolean' => true,
    'integer' => p['minimum'] ?? 2026,
    'object' => {'from': '2026-10-01'},
    _ => name == 'currency' ? 'USD' : 'trade.sales_invoice',
  };
}

/// A target of [kind] with every field of its variant filled.
JsonMap _full(String kind, JsonMap variant) => {
  'kind': kind,
  for (final MapEntry(:key, :value) in asJsonMap(variant['properties']).entries)
    if (key != 'kind') key: _sample(key, asJsonMap(value)),
};

/// A target of [kind] with only the required fields.
JsonMap _required(String kind, JsonMap variant) {
  final full = _full(kind, variant);
  final required = asJsonList(variant['required']).toSet();
  return {
    for (final e in full.entries)
      if (required.contains(e.key)) e.key: e.value,
  };
}

/// A menu with one processor routed to a client screen.
final _sections = [
  SectionInfo(
    code: 'closing',
    label: 'Закриття',
    order: 1,
    groups: [
      SectionGroup.fromJson({
        'code': 'processors',
        'label': 'Обробки',
        'items': [
          {
            'kind': 'PROCESSOR',
            'code': 'trade.sales_invoice',
            'label': 'Закриття місяця',
            'route': '/closing',
            // Its screen shows the working period, so a target names its month
            // (for one without it, see target_place_test).
            'onMonth': true,
          },
        ],
      }),
    ],
  ),
];

void main() {
  group('the kinds of the schema of the server', () {
    test('every kind of the schema has a class, and every class a kind of '
        'the schema', () {
      final schema = _schemaKinds().keys.toSet();
      final client = {for (final k in TargetKind.values) k.wire};
      expect(
        schema.difference(client),
        isEmpty,
        reason:
            'a kind of the server the client cannot open: add it to '
            'TargetKind, Target.parse and targetPlace',
      );
      expect(client.difference(schema), isEmpty);
    });

    test('a target of every kind, with all of its fields and with the '
        'required ones, reads into its class, writes back the same and has a '
        'screen', () {
      for (final MapEntry(key: kind, value: variant)
          in _schemaKinds().entries) {
        for (final json in [_full(kind, variant), _required(kind, variant)]) {
          final target = Target.parse(json);
          expect(target.kind.wire, kind);
          expect(target.toJson(), json, reason: '$kind: $json');
          expect(Target.fromParam(target.toParam()), target);
          final place = targetPlace(
            target,
            sections: _sections,
            screens: const {'closing'},
          );
          expect(place, isA<TargetRoute>(), reason: '$kind → $place');
        }
      }
    });
  });

  group('the link', () {
    test('reads the parameter as the server writes it: base64url of the '
        'JSON, without «=» or with it', () {
      expect(const DashboardTarget().toParam(), 'eyJraW5kIjoiREFTSEJPQVJEIn0');
      expect(
        Target.fromParam('eyJraW5kIjoiREFTSEJPQVJEIn0'),
        const DashboardTarget(),
      );
      expect(
        Target.fromParam('eyJraW5kIjoiREFTSEJPQVJEIn0='),
        const DashboardTarget(),
      );
      // Cyrillic in an anchor survives the round trip
      const help = HelpPageTarget('sales', anchor: 'розрахунки-з-покупцями');
      expect(Target.fromParam(help.toParam()), help);
      expect(help.toParam(), isNot(contains('=')));
    });

    test('the fields of a target are written in the order of the type, the '
        'empty ones left out', () {
      expect(
        jsonEncode(
          const ReportTarget(
            'trial_balance',
            params: {'from': '2026-10-01'},
            run: true,
          ).toJson(),
        ),
        '{"kind":"REPORT","code":"trial_balance",'
        '"params":{"from":"2026-10-01"},"run":true}',
      );
      expect(const NewCatalogItemTarget('product').toJson(), {
        'kind': 'NEW_CATALOG_ITEM',
        'type': 'product',
      });
    });

    String messageOf(void Function() read) {
      try {
        read();
      } on TargetError catch (e) {
        return e.message;
      }
      return 'no error';
    }

    test('what is no target says why, in words for the person', () {
      expect(messageOf(() => Target.fromParam('')), contains('не містить'));
      expect(
        messageOf(() => Target.fromParam('%%%не base64%%%')),
        contains('пошкоджене'),
      );
      expect(
        messageOf(() => Target.fromParam('a' * (maxTargetParamLength + 1))),
        contains('задовге'),
      );
      expect(
        messageOf(() => Target.parse(['DASHBOARD'])),
        contains('пошкоджене'),
      );
      expect(
        messageOf(() => Target.parse({'kind': ''})),
        contains('який екран'),
      );
      expect(
        messageOf(() => Target.parse({'kind': 'DOCUMENT'})),
        'Посилання пошкоджене: бракує поля «id»',
      );
      expect(
        messageOf(() => Target.parse({'kind': 'DOCUMENT', 'id': 7})),
        contains('«id» має бути рядком'),
      );
      expect(
        messageOf(
          () => Target.parse({'kind': 'DASHBOARD', 'org': 'x', 'tab': 'y'}),
        ),
        'Посилання пошкоджене: зайві поля «org», «tab»',
      );
      expect(
        messageOf(
          () => Target.parse({
            'kind': 'REPORT',
            'code': 'trial_balance',
            'params': {
              'from': ['2026-10-01'],
            },
          }),
        ),
        contains('«params.from»'),
      );
    });

    test('a kind this version does not know is a refusal of its own, not a '
        'crash', () {
      try {
        Target.fromParam(
          base64Url
              .encode(utf8.encode('{"kind":"HOLOGRAM","code":"x"}'))
              .replaceAll('=', ''),
        );
        fail('no error');
      } on TargetError catch (e) {
        expect(e.unknownKind, isTrue);
        expect(e.message, contains('у цій версії програми не відкривається'));
      }
    });
  });
}
