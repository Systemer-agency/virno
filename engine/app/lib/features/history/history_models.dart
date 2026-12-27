import '../../core/json.dart';
import '../../core/models/document.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/rpc/rpc_exception.dart';
import '../../core/format/plural.dart';

/// The label of an operation that a user made through an AI agent, shown next
/// to their name in the change journal and the versions.
const viaAgentMark = 'через ШІ-агента';

/// `{id, name, kind}` of a user in the journal and the versions; `currentName`
/// if the user was renamed later; [AuditActorKind.agent] means the user acted
/// through an AI agent, that is, the call came with the user's agent token.
class HistoryUser {
  const HistoryUser({
    required this.name,
    this.id,
    this.currentName,
    this.kind = AuditActorKind.person,
  });

  static HistoryUser? fromJsonOrNull(Object? json) {
    if (json is! Map) return null;
    final r = JsonReader(asJsonMap(json));
    return HistoryUser(
      id: r.optString('id'),
      name: r.stringOr('name', ''),
      currentName: r.optString('currentName'),
      kind: AuditActorKind.parse(r.optString('kind')) ?? AuditActorKind.person,
    );
  }

  final String? id;
  final String name;
  final String? currentName;

  final AuditActorKind kind;

  bool get isAgent => kind == AuditActorKind.agent;

  /// «Анна Коваль» (renamed: «Анна Коваль (тепер Анна Петренко)»; through
  /// an AI agent: «Анна Коваль · через ШІ-агента»).
  String get display {
    final now = currentName;
    final who = now == null || now.isEmpty || now == name
        ? name
        : '$name (тепер $now)';
    return isAgent ? '$who · $viaAgentMark' : who;
  }
}

/// What changed in a version or an operation (`summary`):
/// `{"fields": 2 | ["Ціна", …], "tables": {"goods": {"added": 1, …}}}`; for
/// small objects `before` / `after`.
class ChangeSummary {
  const ChangeSummary({
    this.fieldCount = 0,
    this.fieldLabels = const [],
    this.tables = const {},
    this.before,
    this.after,
  });

  static ChangeSummary? fromJsonOrNull(Object? json) {
    if (json is! Map) return null;
    final r = JsonReader(asJsonMap(json));
    final fields = r['fields'];
    final labels = fields is List
        ? [for (final f in fields) f.toString()]
        : const <String>[];
    return ChangeSummary(
      fieldCount: fields is num ? fields.toInt() : labels.length,
      fieldLabels: labels,
      tables: {
        for (final e in r.mapOr('tables').entries)
          if (e.value is Map)
            e.key: TableChangeCount.fromJson(asJsonMap(e.value)),
      },
      before: r['before'],
      after: r['after'],
    );
  }

  final int fieldCount;

  /// The labels of the changed header fields, when the server names them.
  final List<String> fieldLabels;
  final Map<String, TableChangeCount> tables;
  final Object? before;
  final Object? after;

  bool get isEmpty =>
      fieldCount == 0 &&
      tables.values.every((t) => t.isEmpty) &&
      before == null &&
      after == null;

  /// «Ціна, Контрагент; Товари: додано 1 рядок» or «змінено 2 поля; Товари:
  /// змінено 2 рядки».
  /// [tableLabel] names a table by its code (`goods` → «Товари»).
  String text({String Function(String table)? tableLabel}) {
    final parts = <String>[
      if (fieldLabels.isNotEmpty)
        fieldLabels.join(', ')
      else if (fieldCount > 0)
        'змінено ${_fields(fieldCount)}',
      for (final e in tables.entries)
        if (!e.value.isEmpty)
          '${tableLabel?.call(e.key) ?? e.key}: ${e.value.text}',
    ];
    return parts.join('; ');
  }

  static String _fields(int n) => counted(n, 'поле', 'поля', 'полів');
}

/// Row counts of one table in a [ChangeSummary].
class TableChangeCount {
  const TableChangeCount({this.added = 0, this.removed = 0, this.changed = 0});

  factory TableChangeCount.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return TableChangeCount(
      added: r.intOr('added', 0),
      removed: r.intOr('removed', 0),
      changed: r.intOr('changed', 0),
    );
  }

  final int added;
  final int removed;
  final int changed;

  bool get isEmpty => added == 0 && removed == 0 && changed == 0;

  /// «додано 1 рядок, вилучено 1 рядок, змінено 2 рядки», spelled out in words
  /// because marks like «+1, −1, ~2» read as codes.
  String get text => [
    if (added > 0) 'додано ${_rows(added)}',
    if (removed > 0) 'вилучено ${_rows(removed)}',
    if (changed > 0) 'змінено ${_rows(changed)}',
  ].join(', ');

  static String _rows(int n) => counted(n, 'рядок', 'рядки', 'рядків');
}

/// One saved version of a document or a catalog item, as the history table
/// shows it (`doc.version.list`, `catalog.version.list`).
class HistoryVersion {
  const HistoryVersion({
    required this.version,
    required this.action,
    this.actionLabel = '',
    this.user,
    this.changedAt = '',
    this.contentChanged = true,
    this.restoredFrom,
    this.summary,
    this.statusLabel,
  });

  /// A version of `doc.version.list` (the model of `core`); [status] names the
  /// status after it (a document that is never posted is not a draft).
  factory HistoryVersion.fromDoc(DocVersion v, {required String status}) =>
      HistoryVersion(
        version: v.version,
        action: v.action,
        actionLabel: v.serverActionLabel ?? '',
        user: v.userName == null
            ? null
            : HistoryUser(id: v.userId, name: v.userName!),
        changedAt: v.changedAt,
        contentChanged: v.contentChanged,
        restoredFrom: v.restoredFrom,
        summary: ChangeSummary.fromJsonOrNull(v.summary),
        statusLabel: status,
      );

  factory HistoryVersion.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HistoryVersion(
      version: r.intOr('version', 0),
      action: r.stringOr('action', ''),
      actionLabel: r.stringOr('actionLabel', ''),
      user: HistoryUser.fromJsonOrNull(r['user']),
      changedAt: r.stringOr('changedAt', ''),
      contentChanged: r.boolOr('contentChanged', true),
      restoredFrom: r.optInt('restoredFrom'),
      summary: ChangeSummary.fromJsonOrNull(r['summary']),
    );
  }

  final int version;
  final String action;

  /// The server's label of [action] (empty from an older server).
  final String actionLabel;

  /// `null` means «Система» (changes made before there were users, service
  /// operations).
  final HistoryUser? user;
  final String changedAt;

  /// `false` for a re-posting that did not change the content.
  final bool contentChanged;
  final int? restoredFrom;
  final ChangeSummary? summary;

  /// The document status after the version («Проведено»).
  final String? statusLabel;

  String get userName => user?.display ?? 'Система';

  /// «Проведено», «Відновлено з версії 2», «Перепроведено (без змін)».
  String get label {
    // The server's label is complete («Перепроведено (без змін)»,
    // «Відновлено з версії 2»).
    if (actionLabel.isNotEmpty) return actionLabel;
    final from = restoredFrom;
    if (from != null) return 'Відновлено з версії $from';
    final base = actionText(action);
    return contentChanged ? base : '$base (без змін)';
  }

  /// Ukrainian label of a version action for a server that sends none.
  static String actionText(String action) =>
      switch (DocVersionAction.parse(action)) {
        DocVersionAction.save => 'Записано',
        DocVersionAction.post => 'Проведено',
        DocVersionAction.unpost => 'Скасовано проведення',
        DocVersionAction.markDeleted => 'Позначено на вилучення',
        DocVersionAction.unmarkDeleted => 'Знято позначку на вилучення',
        null => switch (CatalogVersionAction.parse(action)) {
          CatalogVersionAction.initial => 'Початковий стан',
          CatalogVersionAction.create => 'Створено',
          CatalogVersionAction.restore => 'Відновлено',
          CatalogVersionAction.save => 'Записано',
          CatalogVersionAction.markDeleted => 'Позначено на вилучення',
          CatalogVersionAction.unmarkDeleted => 'Знято позначку на вилучення',
          null => action,
        },
      };
}

/// `from` / `to` of a diff.
class DiffSide {
  const DiffSide({
    this.version,
    this.user,
    this.changedAt = '',
    this.action = '',
  });

  static DiffSide? fromJsonOrNull(Object? json) {
    if (json is! Map) return null;
    final r = JsonReader(asJsonMap(json));
    return DiffSide(
      version: r.optInt('version'),
      user: HistoryUser.fromJsonOrNull(r['user']),
      changedAt: r.stringOr('changedAt', ''),
      action: r.stringOr('action', ''),
    );
  }

  /// `null` for the unsaved form.
  final int? version;
  final HistoryUser? user;
  final String changedAt;
  final String action;
}

/// `{before, after}` for the status or the deletion mark.
class DiffChange {
  const DiffChange({this.before, this.after});

  static DiffChange? fromJsonOrNull(Object? json) {
    if (json is! Map) return null;
    final r = JsonReader(asJsonMap(json));
    return DiffChange(before: r['before'], after: r['after']);
  }

  final Object? before;
  final Object? after;
}

/// A changed field: `{path, label, before, after, beforeText, afterText}`.
class DiffField {
  const DiffField({
    required this.path,
    required this.label,
    this.before,
    this.after,
    this.beforeText = '',
    this.afterText = '',
    this.computed = false,
  });

  factory DiffField.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final path = r.stringOr('path', '');
    return DiffField(
      path: path,
      label: r.stringOr('label', path),
      before: r['before'],
      after: r['after'],
      beforeText: r.optString('beforeText') ?? _text(r['before']),
      afterText: r.optString('afterText') ?? _text(r['after']),
      computed: r.boolOr('computed', false),
    );
  }

  static String _text(Object? v) => v == null ? '' : v.toString();

  final String path;
  final String label;
  final Object? before;
  final Object? after;
  final String beforeText;
  final String afterText;

  /// A total computed by the server, not typed.
  final bool computed;
}

/// `{label, text}` of a column of an added or removed row.
class DiffValue {
  const DiffValue({required this.label, required this.text});

  factory DiffValue.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DiffValue(
      label: r.stringOr('label', ''),
      text: r.stringOr('text', ''),
    );
  }

  final String label;
  final String text;
}

enum RowChange {
  added('+'),
  removed('−'),
  changed('~');

  const RowChange(this.mark);

  final String mark;

  static RowChange parse(String? wire) =>
      RowChange.values.where((c) => c.name == wire).firstOrNull ?? changed;
}

/// A row of a table diff: numbers are 1-based, as in the form.
class DiffRow {
  const DiffRow({
    required this.change,
    this.before,
    this.after,
    this.fields = const [],
    this.values = const [],
  });

  factory DiffRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DiffRow(
      change: RowChange.parse(r.optString('change')),
      before: r.optInt('before'),
      after: r.optInt('after'),
      fields: [for (final f in r.mapList('fields')) DiffField.fromJson(f)],
      values: [for (final v in r.mapList('values')) DiffValue.fromJson(v)],
    );
  }

  final RowChange change;
  final int? before;
  final int? after;

  /// The changed columns of a `changed` row.
  final List<DiffField> fields;

  /// The columns of an `added` / `removed` row.
  final List<DiffValue> values;

  /// «рядок 3» / «рядок 2 → 3».
  String get number {
    final b = before, a = after;
    if (b != null && a != null) return b == a ? '$a' : '$b → $a';
    return '${a ?? b ?? ''}';
  }
}

/// A table of a diff.
class DiffTable {
  const DiffTable({
    required this.table,
    required this.label,
    required this.rows,
  });

  factory DiffTable.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final table = r.stringOr('table', '');
    return DiffTable(
      table: table,
      label: r.stringOr('label', table),
      rows: [for (final row in r.mapList('rows')) DiffRow.fromJson(row)],
    );
  }

  final String table;
  final String label;
  final List<DiffRow> rows;

  int count(RowChange c) => rows.where((r) => r.change == c).length;

  /// «Товари: додано 1, вилучено 0, змінено 1».
  String get heading =>
      '$label: додано ${count(RowChange.added)}, вилучено '
      '${count(RowChange.removed)}, змінено ${count(RowChange.changed)}';
}

/// `doc.version.diff` / `catalog.version.diff`: the same shape for a
/// document (`fields` — envelope, header, comment) and a catalog item
/// (`code`, `name`, `parent`, `isGroup`, `data.*`).
class DiffResult {
  const DiffResult({
    required this.entity,
    required this.id,
    this.type = '',
    this.from,
    this.to,
    this.status,
    this.deletionMark,
    this.fields = const [],
    this.tables = const [],
    this.totals = const [],
    this.unchanged = false,
  });

  factory DiffResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DiffResult(
      entity: r.stringOr('entity', ''),
      id: r.stringOr('id', ''),
      type: r.stringOr('type', ''),
      from: DiffSide.fromJsonOrNull(r['from']),
      to: DiffSide.fromJsonOrNull(r['to']),
      status: DiffChange.fromJsonOrNull(r['status']),
      deletionMark: DiffChange.fromJsonOrNull(r['deletionMark']),
      fields: [for (final f in r.mapList('fields')) DiffField.fromJson(f)],
      tables: [for (final t in r.mapList('tables')) DiffTable.fromJson(t)],
      totals: [for (final t in r.mapList('totals')) DiffField.fromJson(t)],
      unchanged: r.boolOr('unchanged', false),
    );
  }

  final String entity;
  final String id;
  final String type;
  final DiffSide? from;
  final DiffSide? to;
  final DiffChange? status;
  final DiffChange? deletionMark;
  final List<DiffField> fields;
  final List<DiffTable> tables;
  final List<DiffField> totals;

  /// The change is only a re-posting, so there is nothing to show.
  final bool unchanged;

  bool get isEmpty =>
      unchanged ||
      (status == null &&
          deletionMark == null &&
          fields.isEmpty &&
          tables.every((t) => t.rows.isEmpty) &&
          totals.isEmpty);
}

/// Contract names.
typedef DocDiff = DiffResult;
typedef CatalogDiff = DiffResult;
typedef CatalogVersion = HistoryVersion;

/// `data` of 1005:
/// `{kind: CONFLICT, entity, id, currentVersion, yourVersion, changedBy,
/// changedAt, action}`.
class ConflictInfo {
  const ConflictInfo({
    required this.message,
    this.id,
    this.currentVersion,
    this.yourVersion,
    this.changedBy,
    this.changedAt,
    this.action,
  });

  /// The conflict in [e], or `null` if [e] is not a 1005. A 1005 from an older
  /// server (without `data`) gives only the message.
  static ConflictInfo? fromRpc(Object? e) {
    if (e is! RpcException || !e.isConflict) return null;
    final data = e.data;
    if (data is! Map) return ConflictInfo(message: e.message);
    final r = JsonReader(asJsonMap(data));
    return ConflictInfo(
      message: e.message,
      id: r.optString('id'),
      currentVersion: r.optInt('currentVersion'),
      yourVersion: r.optInt('yourVersion'),
      changedBy: HistoryUser.fromJsonOrNull(r['changedBy']),
      changedAt: r.optString('changedAt'),
      action: r.optString('action'),
    );
  }

  final String message;

  final String? id;
  final int? currentVersion;
  final int? yourVersion;
  final HistoryUser? changedBy;
  final String? changedAt;
  final String? action;

  /// Both versions are known, so the diffs can be requested.
  bool get comparable =>
      id != null && currentVersion != null && yourVersion != null;

  /// The author for «Що змінив(-ла) Анна Коваль».
  String get authorShort {
    final name = changedBy?.name.trim() ?? '';
    return name.isEmpty ? 'інший користувач' : name;
  }
}

// --- the journal -----------------------------------------------------------

/// A changed object of an operation (`pri_core_audit_entries` row).
class AuditEntry {
  const AuditEntry({
    required this.id,
    required this.action,
    this.actionLabel = '',
    this.entity = '',
    this.entityLabel = '',
    this.entityId = '',
    this.objectType = '',
    this.objectTypeLabel = '',
    this.label = '',
    this.currentLabel,
    this.version,
    this.summary,
    this.details,
    this.at,
    this.user,
    this.opId,
    this.opTitle,
  });

  factory AuditEntry.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AuditEntry(
      id: r.intOr('id', 0),
      action: r.stringOr('action', ''),
      actionLabel: r.stringOr('actionLabel', ''),
      entity: r.stringOr('entity', ''),
      entityLabel: r.stringOr('entityLabel', ''),
      entityId: r.stringOr('entityId', ''),
      objectType: r.stringOr('objectType', ''),
      objectTypeLabel: r.stringOr('objectTypeLabel', ''),
      label: r.stringOr('label', ''),
      currentLabel: r.optString('currentLabel'),
      version: r.optInt('version'),
      summary: ChangeSummary.fromJsonOrNull(r['summary']),
      details: r.optMap('details'),
      at: r.optString('at'),
      user: HistoryUser.fromJsonOrNull(r['user']),
      opId: r.optInt('opId'),
      opTitle: r.optString('opTitle'),
    );
  }

  final int id;
  final String action;
  final String actionLabel;

  /// The kind of the object, a code from the server's registry
  /// (`audit.kind.list` → `entities`): `document`, `catalog`, `period`, … from
  /// the core, `statements`, `regforms`, … from the modules.
  final String entity;

  /// The name of the kind from the registry of the server («Документ»,
  /// «Фінансова звітність»).
  final String entityLabel;
  final String entityId;
  final String objectType;
  final String objectTypeLabel;

  /// What the object is: its type («Реалізація товарів і послуг»), else the
  /// name of its kind from the registry of the server («Фінансова
  /// звітність»).
  String get kindLabel =>
      objectTypeLabel.isNotEmpty ? objectTypeLabel : entityLabel;

  /// The label at the time of the change.
  final String label;

  /// The current label, if it differs.
  final String? currentLabel;
  final int? version;
  final ChangeSummary? summary;

  /// `audit.operation.get`: the full details (`before` / `after` of small objects).
  final JsonMap? details;

  /// `audit.entry.list`: the operation of the entry.
  final String? at;
  final HistoryUser? user;
  final int? opId;
  final String? opTitle;

  /// «Реалізація товарів і послуг РН-000012 від 20.01.2026» (тепер …).
  String get display {
    final now = currentLabel;
    final base = label.isNotEmpty ? label : '$objectTypeLabel $entityId';
    return now == null || now.isEmpty || now == label
        ? base
        : '$base (тепер «$now»)';
  }

  /// A document or a catalog item: it has versions to compare and open.
  bool get versioned =>
      const [
        AuditEntity.document,
        AuditEntity.catalog,
      ].contains(AuditEntity.parse(entity)) &&
      entityId.isNotEmpty;
}

/// One operation of the journal (`pri_core_audit_operations`).
class AuditOp {
  const AuditOp({
    required this.id,
    this.at = '',
    this.user,
    this.kind = '',
    this.kindLabel = '',
    this.method = '',
    this.title = '',
    this.orgId,
    this.orgName,
    this.client = '',
    this.objects = 0,
    this.entries = const [],
    this.moreEntries = 0,
    this.params,
  });

  factory AuditOp.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final org = r.optMap('org');
    return AuditOp(
      id: r.intOr('id', 0),
      at: r.stringOr('at', ''),
      user: HistoryUser.fromJsonOrNull(r['user']),
      kind: r.stringOr('kind', ''),
      kindLabel: r.stringOr('kindLabel', ''),
      method: r.stringOr('method', ''),
      title: r.stringOr('title', ''),
      orgId: org == null ? null : JsonReader(org).optString('id'),
      orgName: org == null ? null : JsonReader(org).optString('name'),
      client: r.stringOr('client', ''),
      objects: r.intOr('objects', 0),
      entries: [for (final e in r.mapList('entries')) AuditEntry.fromJson(e)],
      moreEntries: r.intOr('moreEntries', 0),
      params: r['params'],
    );
  }

  final int id;
  final String at;
  final HistoryUser? user;
  final String kind;
  final String kindLabel;
  final String method;
  final String title;
  final String? orgId;
  final String? orgName;

  /// `local` or the IP address.
  final String client;
  final int objects;
  final List<AuditEntry> entries;
  final int moreEntries;

  /// `audit.operation.get`: the redacted parameters of the call.
  final Object? params;

  String get userName => user?.display ?? 'Система';

  /// «цей комп'ютер» / IP.
  String get computer =>
      client.isEmpty || client == 'local' ? 'цей комп\'ютер' : client;

  /// «Об'єкт»: the first entry and «і ще N».
  String get objectText {
    if (entries.isEmpty) return objects > 0 ? 'Об\'єктів: $objects' : '';
    final more = (objects > 0 ? objects : entries.length + moreEntries) - 1;
    final first = entries.first.display;
    return more > 0 ? '$first і ще $more' : first;
  }
}

/// A page of `audit.operation.list` / `audit.entry.list`.
class AuditPage {
  const AuditPage({required this.items, this.nextCursor, this.entries});

  factory AuditPage.fromJson(JsonMap json, {bool entries = false}) {
    final r = JsonReader(json);
    return AuditPage(
      items: entries
          ? const []
          : [for (final o in r.mapList('items')) AuditOp.fromJson(o)],
      entries: entries
          ? [for (final e in r.mapList('items')) AuditEntry.fromJson(e)]
          : null,
      nextCursor: r.optInt('nextCursor'),
    );
  }

  final List<AuditOp> items;

  /// `audit.entry.list`: the entries with their operation.
  final List<AuditEntry>? entries;
  final int? nextCursor;
}

/// The filters of `audit.operation.list`.
class AuditQuery {
  const AuditQuery({
    this.from,
    this.to,
    this.users = const [],
    this.kinds = const [],
    this.entity,
    this.objectType,
    this.entityId,
    this.org,
    this.search,
    this.cursor,
    this.limit = 100,
  });

  /// `YYYY-MM-DD`, inclusive.
  final String? from;
  final String? to;
  final List<String> users;
  final List<String> kinds;
  final String? entity;
  final String? objectType;
  final String? entityId;
  final String? org;
  final String? search;
  final int? cursor;
  final int limit;

  AuditQuery copyWith({int? Function()? cursor}) => AuditQuery(
    from: from,
    to: to,
    users: users,
    kinds: kinds,
    entity: entity,
    objectType: objectType,
    entityId: entityId,
    org: org,
    search: search,
    cursor: cursor == null ? this.cursor : cursor(),
    limit: limit,
  );

  /// The filters without the cursor (the report `audit_journal` takes
  /// them as parameters).
  JsonMap filters() => {
    'from': ?from,
    'to': ?to,
    if (users.isNotEmpty) 'users': users,
    if (kinds.isNotEmpty) 'kinds': kinds,
    'entity': ?entity,
    if (objectType != null && objectType!.isNotEmpty) 'objectType': objectType,
    if (entityId != null && entityId!.isNotEmpty) 'entityId': entityId,
    'org': ?org,
    if (search != null && search!.trim().isNotEmpty) 'search': search!.trim(),
  };

  JsonMap toJson() => {...filters(), 'cursor': ?cursor, 'limit': limit};

  @override
  bool operator ==(Object other) =>
      other is AuditQuery && other.toJson().toString() == toJson().toString();

  @override
  int get hashCode => toJson().toString().hashCode;
}

/// `audit.chain.check`.
class AuditVerify {
  const AuditVerify({
    required this.ok,
    this.checked = 0,
    this.nextFromId,
    this.headId,
    this.brokenId,
    this.brokenAt,
    this.brokenReason,
    this.brokenMessage,
  });

  factory AuditVerify.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final broken = r.optMap('broken');
    final b = broken == null ? null : JsonReader(broken);
    return AuditVerify(
      ok: r.boolOr('ok', false),
      checked: r.intOr('checked', 0),
      nextFromId: r.optInt('nextFromId'),
      headId: r.optInt('headId'),
      brokenId: b?.optInt('id'),
      brokenAt: b?.optString('at'),
      brokenReason: b?.optString('reason'),
      brokenMessage: b?.optString('message'),
    );
  }

  final bool ok;
  final int checked;

  /// More to check from this id.
  final int? nextFromId;
  final int? headId;
  final int? brokenId;
  final String? brokenAt;

  /// `hash`, `link`, `entries`, `unsealed`.
  final String? brokenReason;

  /// The server's explanation of the break, if any.
  final String? brokenMessage;

  static String reasonText(String? reason) => switch (reason) {
    'hash' => 'не збігається хеш операції',
    'link' => 'розірвано ланцюжок операцій',
    'entries' => 'змінено записи журналу або версії',
    'unsealed' => 'операцію не завершено',
    _ => reason ?? 'невідома причина',
  };
}

/// `audit.stats.get`.
class AuditStats {
  const AuditStats({
    this.ops = 0,
    this.entries = 0,
    this.docVersions = 0,
    this.catalogVersions = 0,
    this.oldestAt,
    this.retentionDays,
    this.dbBytes,
  });

  factory AuditStats.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return AuditStats(
      ops: r.intOr('ops', 0),
      entries: r.intOr('entries', 0),
      docVersions: r.intOr('docVersions', 0),
      catalogVersions: r.intOr('catalogVersions', 0),
      oldestAt: r.optString('oldestAt'),
      retentionDays: r.optInt('retentionDays'),
      dbBytes: r.optInt('dbBytes'),
    );
  }

  final int ops;
  final int entries;
  final int docVersions;
  final int catalogVersions;
  final String? oldestAt;
  final int? retentionDays;
  final int? dbBytes;
}

/// A `{code, label}` of the journal filters.
class AuditCode {
  const AuditCode({required this.code, required this.label});

  final String code;
  final String label;
}

/// `audit.kind.list`: the groups, actions and entities for the filters.
class AuditKinds {
  const AuditKinds({
    this.kinds = const [],
    this.entities = const [],
    this.actions = const {},
  });

  factory AuditKinds.fromJson(JsonMap json) {
    final r = JsonReader(json);
    AuditCode code(JsonMap m) {
      final c = JsonReader(m);
      return AuditCode(
        code: c.stringOr('code', ''),
        label: c.stringOr('label', c.stringOr('code', '')),
      );
    }

    return AuditKinds(
      kinds: [for (final k in r.mapList('kinds')) code(k)],
      entities: [for (final e in r.mapList('entities')) code(e)],
      actions: {
        for (final a in r.mapList('actions'))
          '${JsonReader(a).stringOr('entity', '')}.'
              '${JsonReader(a).stringOr('action', '')}': JsonReader(a)
              .stringOr('label', ''),
      },
    );
  }

  /// The groups of the journal when the server has no `audit.kind.list`.
  static final fallback = AuditKinds(
    kinds: [
      AuditCode(code: AuditKind.document.wire, label: 'Документи'),
      AuditCode(code: AuditKind.catalog.wire, label: 'Довідники'),
      AuditCode(code: AuditKind.closing.wire, label: 'Закриття періоду'),
      AuditCode(code: AuditKind.period.wire, label: 'Дата заборони змін'),
      AuditCode(code: AuditKind.settings.wire, label: 'Налаштування обліку'),
      AuditCode(code: AuditKind.reporting.wire, label: 'Звітність'),
      AuditCode(code: AuditKind.import.wire, label: 'Імпорт'),
      AuditCode(code: AuditKind.users.wire, label: 'Користувачі й вхід'),
      AuditCode(code: AuditKind.base.wire, label: 'База'),
      AuditCode(code: AuditKind.reportVariants.wire, label: 'Варіанти звітів'),
      AuditCode(code: AuditKind.files.wire, label: 'Файли'),
      AuditCode(
        code: AuditKind.personalExport.wire,
        label: 'Вивантаження персональних даних',
      ),
      AuditCode(code: AuditKind.other.wire, label: 'Інше'),
    ],
  );

  final List<AuditCode> kinds;
  final List<AuditCode> entities;

  /// `entity.action` → label.
  final Map<String, String> actions;
}
