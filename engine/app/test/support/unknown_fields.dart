// What the server's `doc.save` and `catalog.save` reject in the values of a
// document or a catalog item, for a fake server, at every level, as the real
// one does (compared live with `dryRun`):
//
// * a key of the header (of `data` of an item), a table part or a field of a
//   row that the type does not have: `UNKNOWN_FIELD`;
// * a part of a composite value that its field does not have («Невідома частина
//   адреси «zz»»); `presentation` and `<part>$` inside it are not rejected (the
//   server computes the presentation itself);
// * a value of the wrong shape: an object or a list where one value is expected
//   (a scalar, a reference, a part), a list for a composite value;
// * a key with `$` is never rejected (the server reads it as the name it gave).
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

/// The pointers of what the server refuses in [values] with the fields
/// [fields] and the table parts [tables] (name → fields of a row).
List<String> unknownFieldPointers(
  JsonMap values,
  List<FieldMeta> fields,
  Map<String, List<FieldMeta>> tables,
  String prefix,
) {
  final byName = {for (final f in fields) f.name: f};
  final out = <String>[];
  for (final MapEntry(:key, :value) in values.entries) {
    if (key.contains(r'$')) continue;
    if (byName[key] case final f?) {
      out.addAll(_valueProblems(f, value, '$prefix/$key'));
      continue;
    }
    final rowFields = tables[key];
    if (rowFields == null) {
      out.add('$prefix/$key');
      continue;
    }
    if (value is! List) {
      out.add('$prefix/$key');
      continue;
    }
    for (final (i, row) in value.indexed) {
      out.addAll(
        unknownFieldPointers(
          asJsonMap(row),
          rowFields,
          const {},
          '$prefix/$key/$i',
        ),
      );
    }
  }
  return out;
}

List<String> _valueProblems(FieldMeta f, Object? v, String at) {
  if (v == null) return const [];
  switch (f.kind) {
    case FieldKind.composite:
      if (v is String) return const [];
      if (v is! Map) return [at];
      final parts = {for (final p in f.parts) p.name: p};
      return [
        for (final MapEntry(:key, :value) in asJsonMap(v).entries)
          if (key != 'presentation' && !key.contains(r'$'))
            ...switch (parts[key]) {
              final p? => _valueProblems(p, value, '$at/$key'),
              null => ['$at/$key'],
            },
      ];
    case FieldKind.ref:
      return v is String ? const [] : [at];
    // A block of analytics: the codes of the types are data, not fields
    // (`{"<код виду>": "<id>"}`, `{"account", "analytics"}`); the parts of a
    // split row hold the values of its target (`{"share", "parts"}`).
    case FieldKind.analytics ||
        FieldKind.costAddress ||
        FieldKind.analyticsSplit:
      return v is Map ? const [] : [at];
    case FieldKind.string ||
        FieldKind.text ||
        FieldKind.int_ ||
        FieldKind.decimal ||
        FieldKind.amount ||
        FieldKind.qty ||
        FieldKind.price ||
        FieldKind.rate ||
        FieldKind.date ||
        FieldKind.period ||
        FieldKind.bool_ ||
        FieldKind.enum_ ||
        FieldKind.account:
      return v is String || v is num || v is bool ? const [] : [at];
  }
}

/// What `doc.save` of [meta] refuses in [doc]: the header and the table
/// parts.
List<String> unknownDocumentFields(DocumentTypeMeta meta, JsonMap doc) => [
  ...unknownFieldPointers(
    asJsonMap(doc['header'] ?? const <String, Object?>{}),
    meta.fields,
    const {},
    '/header',
  ),
  ...unknownFieldPointers(
    asJsonMap(doc['tables'] ?? const <String, Object?>{}),
    const [],
    {for (final t in meta.tables) t.name: t.fields},
    '/tables',
  ),
];

/// What `catalog.save` of [meta] refuses in [item]: `data` and its table
/// parts.
List<String> unknownCatalogFields(CatalogTypeMeta meta, JsonMap item) =>
    unknownFieldPointers(
      asJsonMap(item['data'] ?? const <String, Object?>{}),
      meta.fields,
      {for (final t in meta.tables) t.name: t.fields},
      '/data',
    );

/// The server's 1001 response for [pointers].
RpcException unknownFieldsError(List<String> pointers) => RpcException(
  code: RpcErrorCode.validation,
  message: [for (final p in pointers) 'Невідоме поле «${p.split('/').last}»']
      .join('; '),
  data: {
    'kind': 'VALIDATION',
    'messages': [
      for (final p in pointers)
        {
          'pointer': p,
          'code': 'UNKNOWN_FIELD',
          'message': 'Невідоме поле «${p.split('/').last}»',
        },
    ],
  },
);
