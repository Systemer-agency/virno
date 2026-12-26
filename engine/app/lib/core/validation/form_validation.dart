/// Client-side checks of document and catalog forms with the LIVR rules the
/// server publishes in the metadata (`meta.documentTypes[].livr`,
/// `meta.catalogTypes[].livr`): format errors and missing required fields
/// appear before anything is sent, with the same paths and texts as the
/// server's error 1001.
///
/// Only what the rules can decide without the database is checked here;
/// references, accounts of the chart and the business rules of a type stay on
/// the server.
library;

import 'package:livr/livr.dart';

import '../json.dart';
import '../models/catalog.dart';
import '../models/document.dart';
import '../models/meta.dart';
import '../rpc/rpc_exception.dart';
import 'livr_messages.dart';
import 'livr_rules.dart';

/// Headline of a client-side validation error.
const formCheckMessage = 'Перевірте заповнення полів';

/// The 1001 error the server would return for [messages].
RpcException clientValidationError(List<FieldMessage> messages) => RpcException(
  code: RpcErrorCode.validation,
  message: formCheckMessage,
  data: {
    'kind': 'VALIDATION',
    'source': 'client',
    'messages': [
      for (final m in messages) {'field': m.field, 'message': m.message},
    ],
  },
);

/// Whether [error] was found on the client (no request was sent).
bool isClientValidation(Object? error) =>
    error is RpcException &&
    error.data is Map &&
    (error.data as Map)['source'] == 'client';

/// A compiled schema; [validator] is `null` when the schema does not
/// compile on the client.
class _Compiled {
  const _Compiled(this.validator);
  final Validator<Map<String, Object?>>? validator;
}

final _validators = Expando<_Compiled>();

/// A validator of [schema], compiled once per schema object.
Validator<Map<String, Object?>>? _validatorOf(JsonMap schema) =>
    (_validators[schema] ??= _Compiled(apiValidator(schema))).validator;

String? _segName(PathSeg? s) => s is FieldSeg ? s.name : null;

/// Labels of the document fields besides its header and tables
/// (`engine/crates/engine/src/platform/api/usecase/document.rs`).
const _envelopeLabels = {
  'id': 'Ідентифікатор',
  'type': 'Вид документа',
  'org': 'Організація',
  'number': DocNumber.label,
  'date': 'Дата',
  'seq': 'Порядок у межах дати',
  'status': 'Стан',
  'deletionMark': 'Позначка на вилучення',
  'version': 'Версія',
  'basedOn': 'Документ-підстава',
  'comment': 'Коментар',
  'header': 'Шапка документа',
  'tables': 'Табличні частини',
  'totals': 'Підсумки',
};

LivrFieldLabel _metaLabel(FieldMeta f, [String? row]) => LivrFieldLabel(
  label: f.label,
  row: row,
  kind: f.kind,
  blankText: f.blankText,
);

LivrFieldLabel _documentLabel(DocumentTypeMeta meta, List<PathSeg> path) {
  final first = _segName(path.firstOrNull);
  if (first == 'header' && path.length > 1) {
    final name = _segName(path[1]);
    final f = meta.fields.where((f) => f.name == name).firstOrNull;
    return f == null ? const LivrFieldLabel() : _metaLabel(f);
  }
  if (first == 'tables' && path.length > 1) {
    final table = meta.table(_segName(path[1]) ?? '');
    if (table == null) return const LivrFieldLabel();
    if (path.length > 2 && path[2] is IndexSeg) {
      final index = (path[2] as IndexSeg).index;
      final row = '${table.label}, рядок ${index + 1}';
      if (path.length > 3) {
        final name = _segName(path[3]);
        final f = table.fields.where((f) => f.name == name).firstOrNull;
        return f == null ? const LivrFieldLabel() : _metaLabel(f, row);
      }
      return LivrFieldLabel(label: 'Рядок', row: row);
    }
    return LivrFieldLabel(label: table.label);
  }
  if (path.length == 1 && first != null) {
    return LivrFieldLabel(label: _envelopeLabels[first]);
  }
  return const LivrFieldLabel();
}

/// `header.counterparty` → `counterparty`, `tables.goods[1].qty` →
/// `goods[1].qty`: the paths of the server's document messages.
String _documentPath(String path) {
  for (final part in const ['header.', 'tables.']) {
    if (path.startsWith(part)) return path.substring(part.length);
  }
  return path;
}

/// Header and other fields first, then table rows by table (in the order of
/// the metadata) and row number, as the server orders them.
void _sortDocumentMessages(List<FieldMessage> messages, List<String> tables) {
  (int, int, int) key(FieldMessage m) {
    final field = m.field ?? '';
    final bracket = field.indexOf('[');
    if (bracket < 0) return (0, 0, 0);
    final t = tables.indexOf(field.substring(0, bracket));
    final close = field.indexOf(']', bracket);
    final row = int.tryParse(field.substring(bracket + 1, close)) ?? 0;
    return (1, t < 0 ? tables.length : t, row);
  }

  final indexed = [for (var i = 0; i < messages.length; i++) (i, messages[i])]
    ..sort((a, b) {
      final ka = key(a.$2);
      final kb = key(b.$2);
      final c = ka.$1 != kb.$1
          ? ka.$1.compareTo(kb.$1)
          : ka.$2 != kb.$2
          ? ka.$2.compareTo(kb.$2)
          : ka.$3 != kb.$3
          ? ka.$3.compareTo(kb.$3)
          : 0;
      return c != 0 ? c : a.$1.compareTo(b.$1);
    });
  messages
    ..clear()
    ..addAll(indexed.map((e) => e.$2));
}

/// [data] of a document without the rows its tables do not store
/// ([TableMeta.skipsBlankRows]).
JsonMap _withoutBlankRows(DocumentTypeMeta meta, JsonMap data) {
  final skipping = meta.tables.where((t) => t.skipsBlankRows);
  if (skipping.isEmpty) return data;
  final tables = {...asJsonMap(data['tables'] ?? const {})};
  for (final t in skipping) {
    final rows = [...asJsonList(tables[t.name])];
    while (rows.isNotEmpty &&
        asJsonMap(rows.last).values.every((v) => v == null || v == '')) {
      rows.removeLast();
    }
    if (tables.containsKey(t.name)) tables[t.name] = rows;
  }
  return {...data, 'tables': tables};
}

/// Field errors of [doc] by the rules of its type: the formats for saving,
/// with the required fields when [post]ing. Empty when the document passes
/// or the server publishes no rules.
List<FieldMessage> validateDocument(
  DocumentTypeMeta meta,
  Document doc, {
  required bool post,
}) {
  final schema = post ? meta.livrPost : meta.livrSave;
  if (schema == null) return const [];
  final validator = _validatorOf(schema);
  if (validator == null) return const [];
  final data = _withoutBlankRows(meta, doc.toJson());
  final result = validator.validate(data);
  if (result is! ValidationFailure) return const [];
  final messages = [
    for (final e in translateLivrErrors(
      result.errors,
      schema,
      data,
      (path) => _documentLabel(meta, path),
    ))
      FieldMessage(field: _documentPath(e.path), message: e.message),
  ];
  _sortDocumentMessages(messages, [for (final t in meta.tables) t.name]);
  return messages;
}

/// Labels of a catalog item besides its data.
const _itemLabels = {
  'id': 'Ідентифікатор',
  'parent': 'Група',
  'isGroup': 'Група (ознака)',
  'data': 'Реквізити',
};

LivrFieldLabel _catalogLabel(CatalogTypeMeta meta, List<PathSeg> path) {
  final first = _segName(path.firstOrNull);
  if (first == 'data' && path.length == 2) {
    final name = _segName(path[1]);
    final f = meta.fields.where((f) => f.name == name).firstOrNull;
    return f == null ? const LivrFieldLabel() : _metaLabel(f);
  }
  if (path.length == 1 && first != null) {
    // The standard fields as the card names them.
    return LivrFieldLabel(
      label: switch (first) {
        'code' => meta.codeLabel,
        'name' => meta.nameLabel,
        _ => _itemLabels[first],
      },
    );
  }
  return const LivrFieldLabel();
}

/// Field errors of a catalog [item] by the rules of its type (paths
/// `name`, `data.inn`, as the server writes them).
List<FieldMessage> validateCatalogItem(CatalogTypeMeta meta, CatalogItem item) {
  final schema = item.isGroup ? meta.livrGroup : meta.livrItem;
  if (schema == null) return const [];
  final validator = _validatorOf(schema);
  if (validator == null) return const [];
  final data = item.toJson();
  final result = validator.validate(data);
  if (result is! ValidationFailure) return const [];
  return [
    for (final e in translateLivrErrors(
      result.errors,
      schema,
      data,
      (path) => _catalogLabel(meta, path),
    ))
      FieldMessage(field: e.path, message: e.message),
  ];
}
