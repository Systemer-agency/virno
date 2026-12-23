// The notices of a response reach the accountant. A field of a method result
// whose schema is a list of `FieldWarning` (`warnings`, `notes`, `problems`,
// `notices`: the notices of the catalogues, `engine::notice::Notices`) is read
// by the client whole, as `ServerNotice` (`JsonReader.notices`), and shown by
// `ServerNotices` or `ServerNotice.line`. Without this test, warnings could go
// unread, such as those of `vat.taxInvoice.generate` («ПН без товарів», «товари
// вгадано», «безперервне постачання») and of `vat.erpn.*`, and a screen could
// keep only the message and drop why it happened and what to do.
//
// The list of fields comes from `docs/api/openrpc.json` (what `rpc.discover`
// returns): a method with a new notice field fails this test until its entry
// below says how the client reads it. A field of a method result is keyed by
// the method (`vat.taxInvoice.generate warnings`). A field inside a named type
// of `components.schemas`, either a shared envelope (`Document`, `CatalogItem`)
// or a type of a result, is keyed once by the type (`#Document warnings`),
// whichever methods return it, because the client reads a type in one model. A
// component the generator names with a `:` (a method result `result:…`, a
// schema factored out of several properties `field:…`) is not such a type: the
// walk goes through it. An entry is one of:
// - `Read(files)`: one of the files reads `.notices('<field>')` and the client
//   calls the method (for a type: one of the methods that return it);
// - `SameAs(method, why)`: the same notices that another method in the table
//   gives earlier (a check before its write);
// - `OwnReader(file, pattern, why)`: a separate surface shows them (the notices
//   of a form field next to the field);
// - `NotCalled(why)`: the client does not call the method (for a type: any
//   method that returns it; its name is in no string of `lib/`); once it does,
//   the entry becomes `Read`.
// And in all of `lib/`, a notice read by `.notices(…)` is not cut down to its
// message (`for (final n in r.notices('x')) n.message`): the cause and the
// action go with it.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

sealed class _Reader {
  const _Reader();
}

/// One of [files] reads the field by `.notices('<field>')`.
final class Read extends _Reader {
  const Read(this.files);
  final List<String> files;
}

/// The notices of [method] (an entry of the table), shown before this one.
final class SameAs extends _Reader {
  const SameAs(this.method, this.why);
  final String method;
  final String why;
}

/// [file] shows them on a separate surface ([pattern] appears in it).
final class OwnReader extends _Reader {
  const OwnReader(this.file, this.pattern, this.why);
  final String file;
  final String pattern;
  final String why;
}

/// The client does not call the method.
final class NotCalled extends _Reader {
  const NotCalled(this.why);
  final String why;
}

const _vatModels = 'lib/features/vat/vat_models.dart';

/// `<method> <path of the field>` or `#<type> <path of the field>` → how the
/// client reads it.
const _readers = <String, _Reader>{
  '#CatalogItem warnings': Read(['lib/core/models/catalog.dart']),
  '#DocListItem damaged': Read(['lib/core/models/document.dart']),
  '#Document choiceNotices': Read(['lib/core/models/document.dart']),
  '#Document warnings': Read(['lib/core/models/document.dart']),
  '#PolicyRecord warnings': Read(['lib/features/settings/settings_api.dart']),
  '#RelatedNode damaged': Read(['lib/core/models/document.dart']),
  '#RetailImportedZReport problems': Read([
    'lib/features/retail/retail_api.dart',
    'lib/features/retail/z_report_file.dart',
  ]),
  '#StatementsCategoryComputation notes': Read([
    'lib/features/statements/statements_page/statements_category_tab.dart',
  ]),
  '#VatImportRow warnings': Read([_vatModels]),
  '#VatImportedDocument warnings': Read([_vatModels]),
  'cash.bankPayments.export warnings': Read([
    'lib/features/bank/bank_models.dart',
  ]),
  'choice.links.calculate notices': Read(['lib/core/models/meta.dart']),
  'fuel.norm.calculate warnings': Read([
    'lib/features/fuel/waybill_norm_panel.dart',
  ]),
  'localtax.calculate problems': NotCalled(
    'розрахунок місцевих податків клієнт не викликає окремо: його дає '
    'закриття місяця',
  ),
  'localtax.minimumTaxLiability.get problems': NotCalled(
    'мінімальне податкове зобов\'язання клієнт не читає окремо',
  ),
  'norms.versions.acceptBuiltin notices': Read([
    'lib/features/settings/settings_api.dart',
  ]),
  'norms.versions.set notices': Read([
    'lib/features/settings/settings_api.dart',
  ]),
  'norms.versions.withdraw notices': Read([
    'lib/features/settings/settings_api.dart',
  ]),
  'org.create warnings': Read(['lib/features/setup/setup_api.dart']),
  'org.diiaCityStatus.set warnings': Read([
    'lib/features/diia_city/diia_city_api.dart',
  ]),
  'org.requisites.validate warnings': OwnReader(
    'lib/core/format/requisites.dart',
    'org.requisites.validate',
    'клієнт питає лише банк IBAN; ті самі перевірки реквізитів поле '
        'показує одразу під час набору (core/format/requisites.dart)',
  ),
  'payroll.payslip.get notices': Read(['lib/core/models/report.dart']),
  'profitTax.capitalWithdrawalTax.get notes': Read([
    'lib/features/diia_city/diia_city_api.dart',
  ]),
  'profitTax.declaration.get notes': NotCalled(
    'декларацію з податку на прибуток клієнт показує пакетом форми ДПС '
    '(regforms), не цим методом',
  ),
  'rates.check warnings': Read([
    'lib/features/settings/settings_page/exchange_rates_view.dart',
  ]),
  'rates.import warnings': Read([
    'lib/features/settings/settings_page/exchange_rates_view.dart',
  ]),
  'rates.set warnings': SameAs(
    'rates.check',
    'rates.set повторює закриті періоди rates.check, які бухгалтер '
        'підтвердив перед записом',
  ),
  'report.run notices': Read(['lib/core/models/report.dart']),
  'setup.preview warnings': Read(['lib/features/setup/setup_api.dart']),
  'vat.correctionPlan.get notes': Read([_vatModels]),
  'vat.declaration.get notes': Read([_vatModels]),
  'vat.erpn.explain warnings': Read(['lib/features/vat/vat_api.dart']),
  'vat.erpn.record warnings': Read([_vatModels]),
  'vat.erpn.registerByBuyer warnings': Read([_vatModels]),
  'vat.erpn.submit warnings': Read([_vatModels]),
  'vat.incomingInvoice.import problems': Read([_vatModels]),
  'vat.taxInvoice.generate warnings': Read([_vatModels]),
};

const _schemas = '#/components/schemas/';

/// The notice fields in the results of [doc] (`rpc.discover`), each with the
/// methods whose results have it: `<method> <path>` for a field of a method
/// result, `#<type> <path>` for a field of a named type of `components.schemas`
/// (not a name with `:`). The path uses the property names, with `[]` for the
/// items of a list (`documents[].warnings`).
Map<String, Set<String>> noticeFields(Map<String, Object?> doc) {
  final schemas =
      ((doc['components'] as Map?)?['schemas'] as Map?)
          ?.cast<String, Object?>() ??
      const {};
  final out = <String, Set<String>>{};
  void walk(
    Object? s,
    String owner,
    String path,
    Set<String> seen,
    String method,
  ) {
    if (s is List) {
      for (final e in s) {
        walk(e, owner, path, seen, method);
      }
      return;
    }
    if (s is! Map) return;
    if (s[r'$ref'] case final String ref when ref.startsWith(_schemas)) {
      final name = ref.substring(_schemas.length);
      if (name != 'FieldWarning' && !seen.contains(name)) {
        final (o, p) = name.contains(':') ? (owner, path) : ('#$name', '');
        walk(schemas[name], o, p, {...seen, name}, method);
      }
    }
    if (s['type'] == 'array' || s['items'] != null) {
      final items = s['items'];
      if (items is Map &&
          items[r'$ref'] == '${_schemas}FieldWarning' &&
          path.isNotEmpty) {
        (out['$owner $path'] ??= {}).add(method);
        return;
      }
      walk(items, owner, path.isEmpty ? path : '$path[]', seen, method);
    }
    if (s['properties'] case final Map<Object?, Object?> props) {
      for (final MapEntry(:key, :value) in props.entries) {
        walk(value, owner, path.isEmpty ? '$key' : '$path.$key', seen, method);
      }
    }
    for (final k in const ['allOf', 'anyOf', 'oneOf']) {
      walk(s[k], owner, path, seen, method);
    }
  }

  for (final m in (doc['methods'] as List).cast<Map<String, Object?>>()) {
    final name = m['name']! as String;
    walk((m['result'] as Map?)?['schema'], name, '', {}, name);
  }
  return out;
}

/// The places in [src] (comments blanked) where a notice read by
/// `.notices(…)` is cut down to its message.
final _toMessage = RegExp(
  r"for\s*\(\s*final\s+(\w+)\s+in\s+[\w.()]*notices\('[^']*'\)\s*\)\s*"
  r'(?:if\s*\([^)]*\)\s*)?\1\.message\b'
  r"|notices\('[^']*'\)\s*\.\s*map\(\s*\(\s*(\w+)\s*\)\s*=>\s*\2\.message\b",
);

Iterable<int> messageOnly(String src) =>
    _toMessage.allMatches(blankComments(src)).map((m) => m.start);

/// Whether [src] (comments blanked) has the string literal [method].
bool callsMethod(String src, String method) =>
    blankComments(src).contains("'$method'");

void main() {
  final doc = jsonDecode(
    File('../docs/api/openrpc.json').readAsStringSync(),
  ) as Map<String, Object?>;
  final sources = Map.fromEntries(
    libSources().map((e) => MapEntry(e.$1, e.$2)),
  );
  String source(String path) =>
      sources[path] ?? (throw StateError('$path: немає такого файлу'));
  bool calledAnywhere(String method) =>
      sources.values.any((s) => callsMethod(s, method));

  group('the scanner', () {
    test('finds a list of FieldWarning at its path, a type once, through '
        'the factored schemas', () {
      final fields = noticeFields({
        'components': {
          'schemas': {
            'FieldWarning': {'type': 'object'},
            'result:x.check-or-y.check': {
              'type': 'object',
              'properties': {
                'notes': {
                  'type': 'array',
                  'items': {r'$ref': '#/components/schemas/FieldWarning'},
                },
              },
            },
            'field:warnings': {
              'type': 'array',
              'items': {r'$ref': '#/components/schemas/FieldWarning'},
            },
            'Row': {
              'type': 'object',
              'properties': {
                'warnings': {r'$ref': '#/components/schemas/field:warnings'},
              },
            },
          },
        },
        'methods': [
          {
            'name': 'x.check',
            'result': {
              'schema': {
                'type': 'object',
                'properties': {
                  'rows': {
                    'type': 'array',
                    'items': {r'$ref': '#/components/schemas/Row'},
                  },
                  'notes': {
                    'type': 'array',
                    'items': {r'$ref': '#/components/schemas/FieldWarning'},
                  },
                  'total': {'type': 'string'},
                },
              },
            },
          },
          {
            'name': 'y.check',
            'result': {
              'schema': {
                'allOf': [
                  {r'$ref': '#/components/schemas/result:x.check-or-y.check'},
                  {
                    'type': 'object',
                    'properties': {
                      'row': {r'$ref': '#/components/schemas/Row'},
                    },
                  },
                ],
              },
            },
          },
        ],
      });
      expect(fields, {
        '#Row warnings': {'x.check', 'y.check'},
        'x.check notes': {'x.check'},
        'y.check notes': {'y.check'},
      });
    });

    test('finds a notice cut down to its message, not a whole one', () {
      expect(
        messageOnly("x: [for (final n in r.notices('notes')) n.message],"),
        hasLength(1),
      );
      expect(
        messageOnly("r.notices('w').map((w) => w.message).toList()"),
        hasLength(1),
      );
      expect(
        messageOnly("x: [for (final n in r.notices('n')) n.line],"),
        isEmpty,
      );
      expect(messageOnly("warnings: r.notices('warnings'),"), isEmpty);
      expect(
        messageOnly("// for (final n in r.notices('notes')) n.message"),
        isEmpty,
      );
    });
  });

  final fields = noticeFields(doc);

  test('every field of notices of every method has its reader', () {
    expect(
      fields.keys.toSet().difference(_readers.keys.toSet()),
      isEmpty,
      reason:
          'нове поле повідомлень у відповіді методу: прочитайте його '
          ".notices('<поле>') і покажіть ServerNotices, тоді внесіть сюди",
    );
    expect(
      _readers.keys.toSet().difference(fields.keys.toSet()),
      isEmpty,
      reason: 'такого поля повідомлень у docs/api/openrpc.json уже немає',
    );
  });

  for (final MapEntry(key: field, value: reader) in _readers.entries) {
    final [owner, path] = field.split(' ');
    final leaf = path.split('.').last.replaceAll('[]', '');
    // The methods that return the field. If there are none, the entry is stale,
    // which the test above reports.
    final methods = fields[field] ?? const <String>{};
    test('$field reaches the accountant', () {
      switch (reader) {
        case Read(:final files):
          expect(
            files.any(
              (f) => blankComments(source(f)).contains(".notices('$leaf')"),
            ),
            isTrue,
            reason: "жоден з $files не читає .notices('$leaf')",
          );
          expect(
            methods.any(calledAnywhere),
            isTrue,
            reason: 'клієнт не викликає жодного з $methods ($owner)',
          );
        case SameAs(method: final other, :final why):
          expect(why, isNotEmpty);
          expect(
            _readers.entries.any(
              (e) => e.key.startsWith('$other ') && e.value is Read,
            ),
            isTrue,
            reason: '$other — не запис Read цієї таблиці',
          );
        case OwnReader(:final file, :final pattern, :final why):
          expect(why, isNotEmpty);
          expect(source(file), contains(pattern));
        case NotCalled(:final why):
          expect(why, isNotEmpty);
          expect(
            methods.where(calledAnywhere),
            isEmpty,
            reason:
                'клієнт тепер викликає метод $owner: прочитайте $path '
                "через .notices('$leaf') і зробіть запис Read",
          );
      }
    });
  }

  test('no notice is cut down to its message', () {
    final found = [
      for (final MapEntry(key: path, value: src) in sources.entries)
        for (final at in messageOnly(src)) '$path:${lineOf(src, at)}',
    ];
    expect(
      found,
      isEmpty,
      reason:
          'повідомлення відповіді — ServerNotice цілком: ServerNotices або '
          'ServerNotice.line (причина й дія — з ним)',
    );
  });
}
