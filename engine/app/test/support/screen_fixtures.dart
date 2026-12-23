// The fixture of the generic run of the screens: the server metadata (every
// document type, every catalog and every report of the build:
// `test/support/meta/*.json`, `meta.*` of the demo database;
// `test/support/meta/README.md` says how to take them anew) and the screen data
// made from it for the worst case a working database has: sums in tens of
// millions, long names of counterparties, a table part of twelve rows, every
// header field filled. The report results are those of the demo database
// (`reports_run.json`), since their columns come with the result, not with the
// metadata. All data is made up.
import 'dart:convert';
import 'dart:io';

import 'package:oblik/core/json.dart';

import 'fake_rpc.dart';
import 'fixtures.dart';
import 'support_dir.dart';

List<Object?> _read(String file) =>
    asJsonList(jsonDecode(File('$supportDir/meta/$file').readAsStringSync()));

/// `meta.documentTypes` of the server.
final List<Object?> dumpedDocumentTypes = _read('document_types.json');

/// `meta.catalogTypes` of the server.
final List<Object?> dumpedCatalogTypes = _read('catalog_types.json');

/// `meta.reports` of the server.
final List<Object?> dumpedReports = _read('reports.json');

/// `report.run` of the demo database for each report that ran there, by code
/// (`{code, params, result}`, with rows cut to [reportRowsKept]).
final Map<String, JsonMap> dumpedReportRuns = {
  for (final r in _read('reports_run.json'))
    asJsonMap(r)['code']! as String: asJsonMap(asJsonMap(r)['result']),
};

/// How many rows of a report the fixture keeps: more than a window shows.
const reportRowsKept = 40;

/// The rows of a table part of a sample document: more than the budget of a
/// small window («≥ 8 рядків головної таблиці»).
const sampleRows = 12;

/// A sum of a working enterprise: tens of millions, with kopecks.
const sampleAmount = '12345678.90';

/// A catalog record name as long as a real one.
const sampleRefName = 'ТОВ «Торговельний дім «Південний Буг»»';

/// A line of text as long as a real payment purpose.
const sampleText =
    'Оплата за товари згідно з договором поставки № 145/26 від 02.03.2026';

/// The id of the [i]-th sample record of a kind ([kind]: two hex digits).
String sampleId(int kind, int i) =>
    '0192f000-0000-7000-8000-${kind.toRadixString(16).padLeft(2, '0')}'
    '${i.toRadixString(16).padLeft(10, '0')}';

/// The first table part of [type] (of a document or a catalog), the main table
/// of its form; `null` if it has none.
String? mainTableOf(Object? type) {
  final tables = asJsonList(asJsonMap(type)['tables'] ?? const []);
  return tables.isEmpty ? null : asJsonMap(tables.first)['name'] as String?;
}

/// The id of the sample document of the [i]-th type of [dumpedDocumentTypes].
String sampleDocumentId(int i) => sampleId(0x5d, i);

/// The id of the sample record of the [i]-th catalog of [dumpedCatalogTypes].
String sampleItemId(int i) => sampleId(0x5c, i);

/// The enum value with the longest label: the widest a cell has to show.
Object? _longestEnum(JsonMap f) {
  final values = asJsonList(f['enumValues'] ?? const []);
  if (values.isEmpty) return null;
  final longest = values
      .map(asJsonMap)
      .reduce(
        (a, b) => '${a['label']}'.length >= '${b['label']}'.length ? a : b,
      );
  return longest['value'];
}

String _longestEnumLabel(JsonMap f) {
  final v = _longestEnum(f);
  for (final e in asJsonList(f['enumValues'] ?? const [])) {
    final m = asJsonMap(e);
    if (m['value'] == v) return '${m['label']}';
  }
  return '';
}

String _cut(JsonMap f, String text) {
  final max = asJsonMap(f['constraints'] ?? const {})['maxLength'];
  return max is int && text.length > max ? text.substring(0, max) : text;
}

/// Writes the value of [f] and the names beside it (`<name>$`) into [out].
void _fill(JsonMap f, JsonMap out, int row) {
  final name = f['name']! as String;
  switch (f['kind']) {
    case 'AMOUNT':
      out[name] = sampleAmount;
    case 'QTY':
      out[name] = '12345.678';
    case 'PRICE':
      out[name] = '98765.4321';
    case 'DECIMAL':
      out[name] = '12345.67';
    case 'INT':
      out[name] = 1234;
    case 'RATE':
      out[name] = '41.2345';
    case 'DATE':
      out[name] = '2026-03-15';
    case 'PERIOD':
      out[name] = '2026-03';
    case 'BOOL':
      out[name] = true;
    case 'ENUM':
      final v = _longestEnum(f);
      if (v != null) {
        out[name] = v;
        out['$name\$'] = _longestEnumLabel(f);
      }
    case 'STRING':
      // A currency code is a code (`USD`), not a line of text: the totals of a
      // document in a currency show it beside every amount.
      out[name] = name == 'currencyCode' ? 'USD' : _cut(f, sampleText);
    case 'TEXT':
      out[name] = '$sampleText. $sampleText.';
    case 'REF':
      out[name] = sampleId(0x5e, row);
      out['$name\$'] = sampleRefName;
    case 'ACCOUNT':
      out[name] = '361';
      out['$name\$'] = 'Розрахунки з вітчизняними покупцями';
    case 'COMPOSITE':
      final parts = <String, Object?>{};
      for (final p in asJsonList(f['parts'] ?? const [])) {
        _fill(asJsonMap(p), parts, row);
      }
      out[name] = {...parts, 'presentation': sampleText};
  }
}

/// A document of [type] (an entry of [dumpedDocumentTypes]) filled for the
/// worst case: every header field, [rows] rows in every table part, every
/// total. A `null` [id] means a new document (`doc.new`).
JsonMap sampleDocument(
  JsonMap type, {
  String? id,
  String status = 'POSTED',
  int rows = sampleRows,
}) {
  final header = <String, Object?>{};
  for (final f in asJsonList(type['fields'])) {
    _fill(asJsonMap(f), header, 0);
  }
  final tables = <String, Object?>{
    for (final t in asJsonList(type['tables'] ?? const []))
      asJsonMap(t)['name']! as String: [
        for (var r = 0; r < rows; r++)
          (() {
            final row = <String, Object?>{};
            for (final f in asJsonList(asJsonMap(t)['fields'])) {
              _fill(asJsonMap(f), row, r);
            }
            return row;
          })(),
      ],
  };
  final saved = id != null;
  return {
    'id': id ?? draftId,
    'type': type['code'],
    'org': orgId,
    'number': saved ? '${type['numberPrefix'] ?? 'ДК-'}000012' : '',
    'date': '2026-03-15',
    'seq': saved ? 41 : 0,
    'status': saved ? status : 'DRAFT',
    'deletionMark': false,
    'version': saved ? 3 : 0,
    'typeLabel': type['label'],
    r'org$': 'ТОВ «Приклад Трейд»',
    'basedOn': null,
    'comment': '',
    'header': header,
    'tables': tables,
    'totals': {
      for (final t in asJsonList(type['totalLabels'] ?? const []))
        asJsonMap(t)['key']! as String: sampleAmount,
    },
  };
}

/// A record of catalog [type] (an entry of [dumpedCatalogTypes]) with every
/// field filled and [rows] rows in every table.
JsonMap sampleItem(JsonMap type, String id, {int rows = sampleRows}) {
  final data = <String, Object?>{};
  for (final f in asJsonList(type['fields'])) {
    _fill(asJsonMap(f), data, 0);
  }
  for (final t in asJsonList(type['tables'] ?? const [])) {
    final table = asJsonMap(t);
    data[table['name']! as String] = [
      for (var r = 0; r < rows; r++)
        (() {
          final row = <String, Object?>{};
          for (final f in asJsonList(table['fields'])) {
            _fill(asJsonMap(f), row, r);
          }
          return row;
        })(),
    ];
  }
  return {
    'id': id,
    'type': type['code'],
    'code': '00012',
    'name': sampleRefName,
    'parent': null,
    r'parent$': null,
    'isGroup': false,
    'org': type['orgScoped'] == true ? orgId : null,
    'deletionMark': false,
    'data': data,
    'version': 1,
  };
}

/// The server for the run of the screens: [standardRpc] with the metadata of
/// the build, a sample document of every type (`doc.get` by [sampleDocumentId],
/// `doc.new`), a sample record of every catalog (`catalog.get`,
/// `catalog.list`), journals of [sampleRows] documents and the report results
/// of the demo database.
FakeRpc screenRpc() {
  final docs = <String, JsonMap>{
    for (var i = 0; i < dumpedDocumentTypes.length; i++)
      sampleDocumentId(i): sampleDocument(
        asJsonMap(dumpedDocumentTypes[i]),
        id: sampleDocumentId(i),
      ),
  };
  final docTypes = {
    for (final t in dumpedDocumentTypes) asJsonMap(t)['code']! as String: t,
  };
  final catalogs = <String, (int, JsonMap)>{
    for (var i = 0; i < dumpedCatalogTypes.length; i++)
      asJsonMap(dumpedCatalogTypes[i])['code']! as String: (
        i,
        asJsonMap(dumpedCatalogTypes[i]),
      ),
  };
  JsonMap itemOf(String type, [int n = 0]) {
    final (i, meta) = catalogs[type]!;
    return sampleItem(meta, n == 0 ? sampleItemId(i) : sampleId(0x5f, n));
  }

  return standardRpc()
    ..onValue('meta.documentTypes', dumpedDocumentTypes)
    ..onValue('meta.catalogTypes', dumpedCatalogTypes)
    ..onValue('meta.reports', dumpedReports)
    ..on('doc.get', (p) => docs[p['id']] ?? docs.values.first)
    ..on(
      'doc.new',
      (p) => sampleDocument(asJsonMap(docTypes[p['type']] ?? const {})),
    )
    ..on('doc.recalculate', (p) => asJsonMap(p['doc']))
    ..onValue('doc.movements.get', movementsJson)
    ..onValue('links.get', relatedJson)
    ..onValue('doc.version.list', versionsJson)
    ..onValue('attachment.list', {
      'owner': {'label': sampleRefName},
      'items': <JsonMap>[],
      'limits': {
        'maxBytes': 20 * 1024 * 1024,
        'maxLabel': '20 МБ',
        'extensions': ['pdf', 'png', 'jpg'],
        'maxFiles': 10,
      },
    })
    ..onValue('print.form.list', <JsonMap>[])
    ..onValue('doc.basedOnOption.list', <JsonMap>[])
    ..onValue('report.variant.list', <JsonMap>[])
    ..on('doc.list', (p) {
      final types = asJsonList(p['types'] ?? const []);
      final type = types.isEmpty ? null : docTypes['${types.first}'];
      final docs = [
        for (var i = 0; i < sampleRows; i++)
          {
            ...sampleDocument(
              asJsonMap(type ?? dumpedDocumentTypes.first),
              id: sampleId(0x5b, i),
            ),
            'total': sampleAmount,
            'counterparty': sampleId(0x5e, i),
            r'counterparty$': sampleRefName,
          },
      ];
      return page(docs);
    })
    ..on('catalog.get', (p) => itemOf('${p['type']}'))
    ..on('catalog.list', (p) {
      final type = '${p['type']}';
      // The shell uses the organizations of the fixtures.
      if (type == 'organization') return page(organizations);
      if (!catalogs.containsKey(type)) return page(const []);
      return page([for (var n = 0; n < sampleRows; n++) itemOf(type, n)]);
    })
    ..on('report.run', (p) {
      final run = dumpedReportRuns[p['code']];
      if (run == null) {
        throw StateError('звіту ${p['code']} немає у фікстурі');
      }
      return run;
    });
}
