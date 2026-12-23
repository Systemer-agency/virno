import '../../core/api/ledger_api.dart';
import '../../core/api/ref_texts.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/prepared_values.dart';

/// The header and the table parts of an initial body of a new document of
/// [meta]: what the type has, and what of the body it does not have, one line
/// each for the user; [changed] holds the paths of the values taken
/// (`counterparty`, `goods[0].item`), which are the `changed` of the first
/// `doc.recalculate`; [refs] holds the references taken, to be named by the
/// server.
typedef PreparedDocumentParts = ({
  JsonMap header,
  Map<String, List<JsonMap>> tables,
  List<String> notAccepted,
  List<String> changed,
  List<RefSlot> refs,
});

/// The keys of a body taken at its top: the rest of a `Document` of the
/// server ([_answerKeys]) is not input, anything else is not taken.
const preparedDocumentKeys = {
  'type',
  'org',
  'date',
  'number',
  'basedOn',
  'comment',
  'header',
  'tables',
};

/// The keys `doc.new` / `doc.recalculate` return besides the input. A body made
/// from a response carries them, but a new draft does not take them: its own
/// id, version, state and sums come from the server.
const _answerKeys = {
  'id',
  'version',
  'status',
  'deletionMark',
  'seq',
  'totals',
  'typeLabel',
  'currency',
  'fieldStates',
  'matrixInfo',
  'availableActions',
  'refAccess',
  'warnings',
  'choiceNotices',
  'businessState',
  'parties',
};

/// Splits an initial [body] of a new document of [meta] (`meta.documentTypes`
/// of the server) by the shared rule for initial bodies ([PreparedValues]).
/// Only values pass: the header fields of the type (`meta.fields`; the details
/// `number`, `date`, `org`, `comment` are top-level keys of the body, not
/// header fields), its table parts and the fields of their rows, each value
/// according to the description of its kind, and no text shown beside a value
/// (`<field>$`, `presentation`). Everything else is listed in
/// [PreparedDocumentParts.notAccepted]. The server's `doc.save` applies the
/// same rule (`UNKNOWN_FIELD`), but it rejects the whole document only when the
/// user saves, and `doc.recalculate` keeps an unknown key and says nothing
/// (engine request l4-1), so the client does not send it.
PreparedDocumentParts preparedDocumentParts(
  DocumentTypeMeta meta,
  JsonMap body,
) {
  final walk = PreparedValues();
  for (final key in body.keys) {
    if (preparedDocumentKeys.contains(key) ||
        _answerKeys.contains(key) ||
        key.contains(r'$')) {
      continue;
    }
    walk.notAccepted.add(
      'Поле «$key» не прийнято: у документа виду «${meta.label}» такого '
      'реквізиту немає',
    );
  }
  final header = walk.takeFields(
    body['header'],
    fields: meta.fields,
    owner: 'у шапці документа виду «${meta.label}»',
    what: 'Шапку документа',
  );
  final tables = <String, List<JsonMap>>{};
  final givenTables = body['tables'];
  if (givenTables != null && givenTables is! Map) {
    walk.notAccepted.add(
      'Табличні частини не прийнято: вони мають бути об\'єктом',
    );
  }
  if (givenTables is Map) {
    for (final MapEntry(:key, :value) in asJsonMap(givenTables).entries) {
      final table = meta.tables.where((t) => t.name == key).firstOrNull;
      if (table == null) {
        walk.notAccepted.add(
          'Табличну частину «$key» не прийнято: у документа виду '
          '«${meta.label}» такої немає',
        );
        continue;
      }
      if (walk.takeRows(value, table, [key]) case final rows?) {
        tables[key] = rows;
      }
    }
  }
  return (
    header: header,
    tables: tables,
    notAccepted: walk.notAccepted,
    changed: walk.changed,
    refs: walk.refs,
  );
}

/// Before the first recalculation, asks the server about every reference of the
/// body ([nameRefs], the names kept in [cache]). A reference the server does
/// not show the user is emptied in [doc], with a line that names neither the
/// kind nor the number of the item. Otherwise the recalculation would reject
/// the whole form for it, and its rejection names the kind of the document the
/// user may not see. Returns [doc] without those references, plus the lines.
Future<(Document, List<String>)> dropUnseenRefs(
  LedgerApi api,
  Document doc,
  List<RefSlot> refs, {
  Map<String, AccountMeta> accounts = const {},
  Map<String, SubcontoKind> kinds = const {},
  required Map<(String, String), String?> cache,
}) async {
  final named = await namePreparedRefs(
    api,
    doc,
    refs,
    accounts: accounts,
    kinds: kinds,
    cache: cache,
  );
  if (named == null) return (doc, const <String>[]);
  final (checked, lines) = named;
  // Only the emptied references are carried over; the names are set after the
  // recalculation, from its response or [cache].
  final header = deepCopyMap(doc.header);
  final tables = {
    for (final e in doc.tables.entries)
      e.key: [for (final r in e.value) deepCopyMap(r)],
  };
  final from = <String, Object?>{...checked.header, ...checked.tables};
  // Adds the table parts to the header map itself for the walk: reference paths
  // start at the header or at a table part.
  final to = header..addAll(tables);
  for (final r in refs) {
    final a = valueSlot(from, r.path);
    final b = valueSlot(to, r.path);
    if (a == null || b == null) continue;
    final (checkedAt, key) = a;
    final (sentAt, _) = b;
    if (checkedAt[key] == null && sentAt[key] != null) sentAt[key] = null;
  }
  header.removeWhere((k, _) => tables.containsKey(k));
  return (doc.copyWith(header: header, tables: tables), lines);
}

/// Returns [doc] (a document of [meta] after the first recalculation) with a
/// name from the server beside every reference of the body ([refs]) that the
/// response did not name ([nameRefs]): the recalculation was rejected (1001),
/// or the server left one unnamed. A subconto takes its type from the account
/// it follows ([FieldMeta.resolveFor] with [accounts] and [kinds]). The
/// returned lines list what is not taken; `null` means there was nothing to
/// name.
Future<(Document, List<String>)?> namePreparedRefs(
  LedgerApi api,
  Document doc,
  List<RefSlot> refs, {
  Map<String, AccountMeta> accounts = const {},
  Map<String, SubcontoKind> kinds = const {},
  Map<(String, String), String?>? cache,
}) async {
  if (refs.isEmpty) return null;
  final values = <String, Object?>{
    ...deepCopyMap(doc.header),
    for (final e in doc.tables.entries)
      e.key: [for (final r in e.value) deepCopyMap(r)],
  };
  final notAccepted = await nameRefs(
    api,
    values,
    refs,
    typeOf: (r, container) => r.field.subcontoOf == null
        ? null
        : r.field.resolveFor(container, accounts, kinds).refType,
    cache: cache,
  );
  final header = {
    for (final e in values.entries)
      if (!doc.tables.containsKey(e.key)) e.key: e.value,
  };
  final tables = {
    for (final name in doc.tables.keys)
      name: [for (final r in values[name]! as List) asJsonMap(r)],
  };
  return (doc.copyWith(header: header, tables: tables), notAccepted);
}
