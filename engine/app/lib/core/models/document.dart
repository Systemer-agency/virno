import '../format/currency.dart';
import '../json.dart';
import 'actions.dart';
import 'analytics_block.dart';
import 'field_states.dart';
import 'meta.dart' show DocumentTypeMeta, MatrixInfo, ValueOutcome;
import 'party.dart';
import 'server_enums.g.dart';
import 'server_notice.dart';

/// The name of a posting status in the journal and on the form.
extension DocStatusLabel on DocStatus {
  String get label => switch (this) {
    DocStatus.draft => 'Чернетка',
    DocStatus.posted => 'Проведено',
  };
}

typedef DocRow = Map<String, Object?>;

/// «Внутрішній №» is the number the program assigns a document on its first
/// save: the label of the field (the server's `standardFields`,
/// `meta::NUMBER_LABEL`), of the journal column and in messages. The form shows
/// it read-only; «⋮ → Змінити номер» changes it (`doc.number.set`). The printed
/// forms keep «№».
abstract final class DocNumber {
  static const label = 'Внутрішній №';

  /// The hint inside the empty number of a new document, which the program
  /// assigns on save. It is short because the field is narrow (one track of the
  /// form grid) and the hint is cut to one line inside it, as with the code of
  /// a new catalog item.
  static const onSaveHint = 'Присвоїть програма';
}

/// A document as returned by `doc.get` / `doc.new` / `doc.save`.
///
/// Instances are immutable: every edit returns a new [Document] with deep
/// copied header/tables so that the form state never aliases server data.
/// Unknown top-level keys are preserved in [extra] and sent back unchanged.
///
/// The party data the server computes and drops on input is read but never sent
/// back: `parties` ([parties]) and the roles next to the party fields
/// (`<field>$role`, `<field>$role$` in the header and the rows). The
/// representations `<field>$` are still sent back; the server drops them too.
class Document {
  Document({
    this.id,
    required this.type,
    required this.org,
    this.number,
    required this.date,
    this.status = DocStatus.draft,
    this.deletionMark = false,
    this.version = 0,
    this.basedOn,
    this.comment = '',
    JsonMap? header,
    Map<String, List<DocRow>>? tables,
    Map<String, String>? totals,
    JsonMap? extra,
    this.choiceNotices = const [],
    this.warnings = const [],
    this.fieldStates = FieldStates.unknown,
    this.matrixInfo = const {},
    this.availableActions = AvailableActions.unknown,
    this.refAccess = RefAccess.all,
    this.businessState,
    this.damaged = const [],
    this.parties = const [],
    this.currency,
  }) : header = header ?? <String, Object?>{},
       tables = tables ?? <String, List<DocRow>>{},
       totals = totals ?? <String, String>{},
       extra = extra ?? <String, Object?>{};

  static const _knownKeys = {
    'id',
    'type',
    'org',
    'number',
    'date',
    'status',
    'deletionMark',
    'version',
    'basedOn',
    'comment',
    'header',
    'tables',
    'analyticsDefaults',
    'totals',
    // Answers about this response only; never sent back.
    'choiceNotices',
    'warnings',
    // The server's state of this instance, recomputed for every answer.
    'fieldStates',
    'matrixInfo',
    'availableActions',
    'refAccess',
    'businessState',
    // The damaged stored values of the document, read again each time.
    'damaged',
    // Computed from the metadata and the operation, dropped on input.
    'parties',
    // The foreign currency of the document, computed for every answer.
    'currency',
  };

  factory Document.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final tablesJson = r.mapOr('tables');
    final id = r.optString('id');
    return Document(
      id: (id == null || id.isEmpty) ? null : id,
      type: r.requireString('type'),
      org: r.stringOr('org', ''),
      number: switch (r.optString('number')) {
        final String n when n.isNotEmpty => n,
        _ => null,
      },
      date: r.stringOr('date', ''),
      status: DocStatus.parse(r.optString('status')) ?? DocStatus.draft,
      deletionMark: r.boolOr('deletionMark', false),
      version: r.intOr('version', 0),
      basedOn: r.optString('basedOn'),
      comment: r.stringOr('comment', ''),
      header: deepCopyMap(r.mapOr('header')),
      tables: {
        for (final e in tablesJson.entries)
          e.key: [
            for (final row in asJsonList(e.value, e.key))
              deepCopyMap(asJsonMap(row, e.key)),
          ],
      },
      totals: {
        for (final e in r.mapOr('totals').entries)
          if (e.value != null) e.key: e.value.toString(),
      },
      extra: {
        for (final e in json.entries)
          if (!_knownKeys.contains(e.key)) e.key: deepCopyJson(e.value),
      },
      choiceNotices: r.notices('choiceNotices'),
      warnings: r.notices('warnings'),
      // Where a value of a block «Аналітика» the document took came from: the
      // hint under its field.
      fieldStates: FieldStates.fromJson(json['fieldStates'])
          .withNotes(AnalyticsDefault.hintsFrom(json['analyticsDefaults'])),
      matrixInfo: MatrixInfo.mapFrom(json['matrixInfo']),
      availableActions: AvailableActions.fromJson(json['availableActions']),
      refAccess: RefAccess.fromJson(json['refAccess']),
      businessState: BusinessState.fromJson(json['businessState']),
      damaged: r.notices('damaged'),
      parties: DocParty.listFrom(json['parties']),
      currency: foreignCurrency(r.optString('currency')),
    );
  }

  final String? id;
  final String type;
  final String org;
  final String? number;

  /// `YYYY-MM-DD`.
  final String date;
  final DocStatus status;
  final bool deletionMark;
  final int version;
  final String? basedOn;
  final String comment;
  final JsonMap header;
  final Map<String, List<DocRow>> tables;
  final Map<String, String> totals;
  final JsonMap extra;

  /// Fields the server cleared or filled because a field they depend on changed
  /// (`doc.recalculate {changed}` / `doc.new`; «Договір очищено: укладено з
  /// іншим контрагентом»). Present only in the answer that made the change;
  /// edits drop them.
  final List<ServerNotice> choiceNotices;

  /// Non-blocking warnings of the document (`warnings: [{field, message}]` of
  /// `doc.get` / `doc.save` / `doc.recalculate`): another counterparty's
  /// contract in a draft, check digits and module checks. Edits keep them until
  /// the next recalc answer replaces them.
  final List<ServerNotice> warnings;

  /// Not stored yet: `doc.new` / `doc.copy` already assign an id, but the
  /// stored version stays 0 until the first `doc.save`.
  bool get isNew => id == null || version == 0;
  bool get isPosted => status == DocStatus.posted;

  /// Reference data of the document type computed by the server and not
  /// stored (`extra` of the response), e.g. `erpn` of tax invoices.
  JsonMap get serverExtra => switch (extra['extra']) {
    final Map<String, Object?> m => m,
    _ => const {},
  };

  /// Field states the server decides for this document (`fieldStates` of
  /// `doc.get` / `doc.recalculate`) for header fields, standard requisites,
  /// table parts and their cells: `visible`, `required`, `readOnly`, `hint`,
  /// `options`. [FieldStates.unknown] for an answer without them (`doc.new`,
  /// `doc.save`). Edits keep them until the next recalc answer replaces them;
  /// they are never sent back.
  final FieldStates fieldStates;

  /// Matrix figures of this document by table (`matrixInfo.<table>` of
  /// `doc.get` / `doc.recalculate` and form commands): what the grid shows
  /// around the cells, such as the columns and totals of a row and the
  /// attributes of a column. Edits keep them until the next answer replaces
  /// them; they are never sent back.
  final Map<String, MatrixInfo> matrixInfo;

  /// Which of the type's commands can run on this document now
  /// (`availableActions` of `doc.get` / `doc.recalculate`), with the reason for
  /// those that cannot. [AvailableActions.unknown] for an answer without them.
  final AvailableActions availableActions;

  /// The kinds of objects the reference fields name that the user cannot
  /// open or create (`refAccess`).
  final RefAccess refAccess;

  /// The document's state in the books, besides its status, computed by the
  /// server on every read (`businessState`): «Не підтверджена обліковими
  /// даними» for an incoming tax invoice. Never sent back.
  final BusinessState? businessState;

  /// The damaged stored values of the document (`damaged`): a value in the
  /// database that cannot be read as its field's type, written by an earlier
  /// version or bypassing the program. The form shows each on its field;
  /// posting and printing are rejected until the accountant fixes the fields
  /// and saves the document. Never sent back.
  final List<ServerNotice> damaged;

  /// The document's filled parties as the server's last answer listed them
  /// (`parties`: the header in field order, then the tables and the rows).
  /// Edits keep them until the next answer; empty with an older server.
  final List<DocParty> parties;

  /// The document's foreign currency (`USD`), that of its amounts and [totals],
  /// under the server's single rule for the currency of a document
  /// (`engine::fx::document_currency`: the `currency` field, the contract, the
  /// currency account or cash desk of a money document); `null` means hryvnias.
  /// Computed for every answer, never sent back.
  final String? currency;

  /// The name of the party to the deal of this document: the settling party
  /// ([parties]), otherwise the one in the type's deal field
  /// ([DocumentTypeMeta.settlingParty]) or, without the metadata, the first
  /// party listed. With an older server, the «Контрагент» requisite as the
  /// header has it. `''` if none.
  String partyName([DocumentTypeMeta? meta]) {
    for (final p in parties) {
      if (p.settles && p.name.isNotEmpty) return p.name;
    }
    if (meta != null) {
      final field = meta.settlingParty?.name;
      return field == null ? '' : header['$field\$']?.toString() ?? '';
    }
    if (parties.firstOrNull case final p? when p.name.isNotEmpty) {
      return p.name;
    }
    return header['$dealPartyField\$']?.toString() ?? '';
  }

  /// Whether the server made the field at [path] of this document read-only
  /// (`fieldStates: {<path>: {readOnly: true}}` of `doc.get` / `doc.recalculate`):
  /// e.g. «Ціни» of a purchase from a nonresident, always «Без ПДВ».
  bool isFieldReadOnly(String path) => fieldStates[path].isReadOnly;

  JsonMap toJson() => {
    ...deepCopyMap(extra),
    'id': ?id,
    'type': type,
    'org': org,
    'number': number ?? '',
    'date': date,
    'status': status.wire,
    'deletionMark': deletionMark,
    'version': version,
    'basedOn': basedOn,
    'comment': comment,
    'header': _withoutRoles(header),
    'tables': {
      for (final e in tables.entries)
        e.key: [for (final r in e.value) _withoutRoles(r)],
    },
    'totals': Map<String, String>.of(totals),
  };

  /// A copy of [values] without the roles of the parties the server
  /// computed (`<field>$role`, `<field>$role$`).
  static JsonMap _withoutRoles(JsonMap values) => {
    for (final e in deepCopyMap(values).entries)
      if (!isPartyRoleKey(e.key)) e.key: e.value,
  };

  Document copyWith({
    String? number,
    String? date,
    String? comment,
    JsonMap? header,
    Map<String, List<DocRow>>? tables,
    Map<String, String>? totals,
    FieldStates? fieldStates,
    bool presentationOnly = false,
  }) {
    // Editing the values makes the server's states outdated until the next
    // answer ([FieldStates.stale]); a new presentation of the same values
    // ([withHeaderRepr], [withCellRepr]) does not.
    final edited =
        !presentationOnly && (date != null || header != null || tables != null);
    final states = fieldStates ?? this.fieldStates;
    return Document(
      id: id,
      type: type,
      org: org,
      // `''` clears the number: the server numbers the document on save.
      number: number == null ? this.number : (number.isEmpty ? null : number),
      date: date ?? this.date,
      status: status,
      deletionMark: deletionMark,
      version: version,
      basedOn: basedOn,
      comment: comment ?? this.comment,
      header: header ?? deepCopyMap(this.header),
      tables: tables ?? _copyTables(),
      totals: totals ?? Map<String, String>.of(this.totals),
      extra: deepCopyMap(extra),
      warnings: warnings,
      fieldStates: edited ? states.outdated : states,
      matrixInfo: matrixInfo,
      availableActions: availableActions,
      refAccess: refAccess,
      businessState: businessState,
      damaged: damaged,
      parties: parties,
      currency: currency,
    );
  }

  Map<String, List<DocRow>> _copyTables() => {
    for (final e in tables.entries)
      e.key: [for (final r in e.value) deepCopyMap(r)],
  };

  List<DocRow> rows(String table) => tables[table] ?? const [];

  /// Sets a header field. `repr` is the textual representation of a
  /// reference (stored as `<field>$`); pass `clearRepr` to drop it.
  Document withHeaderValue(String field, Object? value, {String? repr}) {
    final h = deepCopyMap(header);
    h[field] = value;
    if (repr != null || h.containsKey('$field\$')) h['$field\$'] = repr;
    return copyWith(header: h);
  }

  /// Sets a new presentation [repr] for the same value of the header field
  /// [field] (its item was renamed in the card); this is not an edit of the
  /// document.
  Document withHeaderRepr(String field, String? repr) {
    final h = deepCopyMap(header);
    h['$field\$'] = repr;
    return copyWith(header: h, presentationOnly: true);
  }

  /// [withHeaderRepr] of a cell.
  Document withCellRepr(String table, int row, String field, String? repr) {
    final t = _copyTables();
    final rows = t[table];
    if (rows == null || row < 0 || row >= rows.length) return this;
    rows[row]['$field\$'] = repr;
    return copyWith(tables: t, presentationOnly: true);
  }

  Document withCell(
    String table,
    int row,
    String field,
    Object? value, {
    String? repr,
  }) {
    final t = _copyTables();
    final rows = t[table];
    if (rows == null || row < 0 || row >= rows.length) {
      throw RangeError('Рядок $row відсутній у табличній частині «$table»');
    }
    rows[row][field] = value;
    if (repr != null || rows[row].containsKey('$field\$')) {
      rows[row]['$field\$'] = repr;
    }
    return copyWith(tables: t);
  }

  Document withRowInserted(String table, int index, DocRow row) {
    final t = _copyTables();
    final rows = t.putIfAbsent(table, () => <DocRow>[]);
    rows.insert(index.clamp(0, rows.length), deepCopyMap(row));
    return copyWith(tables: t, fieldStates: fieldStates.withoutRowsOf(table));
  }

  Document withRowRemoved(String table, int index) {
    final t = _copyTables();
    final rows = t[table];
    if (rows == null || index < 0 || index >= rows.length) return this;
    rows.removeAt(index);
    return copyWith(tables: t, fieldStates: fieldStates.withoutRowsOf(table));
  }

  Document withRowMoved(String table, int from, int to) {
    final t = _copyTables();
    final rows = t[table];
    if (rows == null ||
        from < 0 ||
        from >= rows.length ||
        to < 0 ||
        to >= rows.length) {
      return this;
    }
    final r = rows.removeAt(from);
    rows.insert(to, r);
    return copyWith(tables: t, fieldStates: fieldStates.withoutRowsOf(table));
  }
}

/// The header of the column naming whom the documents concern, based on the
/// names they hold (`(name, employees)`: [DocListItem.counterparty] and
/// [DocListItem.employees], the same of a [RelatedNode]): «Контрагент»,
/// «Працівник», «Контрагент або працівник»; `null` if nobody is named.
String? partyColumnLabelOf(Iterable<(String?, bool)> parties) {
  var firms = false;
  var people = false;
  for (final (name, employees) in parties) {
    if (name?.isNotEmpty != true) continue;
    if (employees) {
      people = true;
    } else {
      firms = true;
    }
  }
  return switch ((firms, people)) {
    (true, true) => 'Контрагент або працівник',
    (true, false) => 'Контрагент',
    (false, true) => 'Працівник',
    _ => null,
  };
}

/// Journal row (`doc.list`).
class DocListItem {
  const DocListItem({
    required this.id,
    required this.type,
    required this.typeLabel,
    required this.number,
    required this.date,
    required this.status,
    this.deletionMark = false,
    this.total,
    this.currency,
    this.counterparty,
    this.employees = false,
    this.partyRole,
    this.partyRoleLabel,
    this.partyField,
    this.comment = '',
    this.operation,
    this.operationLabel,
    this.createdBy,
    this.createdAt,
    this.updatedBy,
    this.updatedAt,
    this.availableActions = AvailableActions.unknown,
    this.businessState,
    this.damaged = const [],
  });

  factory DocListItem.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final type = r.requireString('type');
    final author = r.optMap('updatedBy');
    final creator = r.optMap('createdBy');
    return DocListItem(
      id: r.requireString('id'),
      type: type,
      typeLabel: r.stringOr('typeLabel', type),
      number: r.stringOr('number', ''),
      date: r.stringOr('date', ''),
      status: DocStatus.parse(r.optString('status')) ?? DocStatus.draft,
      deletionMark: r.boolOr('deletionMark', false),
      total: r.optDecimal('total'),
      currency: r.optString('currency'),
      // A payroll document has no counterparty, so show whom it concerns: the
      // performer of an act, the employees of a payment.
      counterparty: r.optString(r'counterparty$') ?? r.optString(r'party$'),
      employees:
          r.optString(r'counterparty$') == null &&
          r.optString(r'party$') != null,
      // `doc.list {party}`: the role of the requested party in this document;
      // without it, the deal party's role, if the server sends it next to
      // `counterparty`
      partyRole:
          r.optString('partyRole') ?? r.optString(partyRoleKey(dealPartyField)),
      partyRoleLabel:
          r.optString(r'partyRole$') ??
          r.optString(partyRoleLabelKey(dealPartyField)),
      partyField: r.optString('partyField'),
      comment: r.stringOr('comment', ''),
      operation: r.optString('operation'),
      operationLabel: r.optString(r'operation$'),
      createdBy: creator == null ? null : JsonReader(creator).optString('name'),
      createdAt: r.optString('createdAt'),
      updatedBy: author == null ? null : JsonReader(author).optString('name'),
      updatedAt: r.optString('updatedAt'),
      availableActions: AvailableActions.fromJson(json['availableActions']),
      businessState: BusinessState.fromJson(json['businessState']),
      damaged: r.notices('damaged'),
    );
  }

  final String id;
  final String type;
  final String typeLabel;
  final String number;
  final String date;
  final DocStatus status;
  final bool deletionMark;
  final String? total;

  /// The foreign currency code of [total] (`USD`); `null` for hryvnias. Without
  /// it, a USD amount would stand among hryvnia amounts with no currency shown.
  final String? currency;
  final String? counterparty;

  /// [counterparty] names the employees the document concerns (`party$` of
  /// `doc.list`: a payroll document without a counterparty), not a
  /// counterparty.
  final bool employees;

  /// The header of the column that shows [counterparty] of [rows], based on
  /// their contents: «Контрагент», «Працівник», or «Контрагент або працівник»
  /// when the rows have both (otherwise «Нещодавні» of «Зарплата» would show
  /// employees under «Контрагент»). `null` if no row names anybody, so the
  /// column is not needed.
  static String? partyColumnLabel(Iterable<DocListItem> rows) =>
      partyColumnLabelOf([for (final d in rows) (d.counterparty, d.employees)]);

  /// The role of the party (`UPPER_SNAKE` code: `BUYER`, `SUPPLIER`) and its
  /// label («Покупець»): for the requested party (`doc.list {party}`:
  /// `partyRole`, `partyRole$`), otherwise for the party of the deal
  /// (`counterparty$role`, `counterparty$role$`). `null` if there is no role,
  /// or with an older server.
  final String? partyRole;
  final String? partyRoleLabel;

  /// The field that holds the requested party (`doc.list {party}`):
  /// `counterparty`, `employee`, `recipient`…
  final String? partyField;
  final String comment;

  /// The document's operation kind (`doc.list … operation`, `operation$`: the
  /// header field «Вид операції» of its type), as a code and its name; `null`
  /// if the type has no such field.
  final String? operation;
  final String? operationLabel;

  /// The document's author (`doc.list … createdBy.name`); `null` if unknown (an
  /// older server).
  final String? createdBy;

  /// When it was created (ISO 8601): «Дата створення».
  final String? createdAt;

  /// Who last changed the document (`doc.list … updatedBy.name`), shown as
  /// «Змінив»; `null` for documents written before there was a journal of
  /// changes.
  final String? updatedBy;

  /// When it was changed last (ISO 8601).
  final String? updatedAt;

  /// The commands the journal can run on this row (`copy`, `markDeletion`,
  /// `post`, `unpost`, `print`), with the reason for any that cannot run now
  /// (`doc.list … availableActions`, the same as in `doc.get`).
  final AvailableActions availableActions;

  /// The document's state in the books (`businessState`, as in `doc.get`).
  final BusinessState? businessState;

  /// The damaged stored values of the document (`damaged`, as in `doc.get`):
  /// the row stays in the journal with a marker and still opens, and its amount
  /// is missing if it cannot be read.
  final List<ServerNotice> damaged;
}

/// The state of a document in the books, besides its posting status
/// (`businessState` of `doc.get` and `doc.list`). The server computes it from
/// the books, and it changes with them: for example, «Не підтверджена
/// обліковими даними» for an incoming tax invoice whose credit the first event
/// does not cover yet.
class BusinessState {
  const BusinessState({
    required this.code,
    required this.label,
    this.outcome = ValueOutcome.neutral,
    this.hint,
  });

  /// `null` for an answer without the state.
  static BusinessState? fromJson(Object? json) {
    if (json is! Map<String, Object?>) return null;
    final r = JsonReader(json);
    final code = r.stringOr('code', '');
    if (code.isEmpty) return null;
    return BusinessState(
      code: code,
      label: r.stringOr('label', code),
      outcome: ValueOutcome.parse(json['outcome']) ?? ValueOutcome.neutral,
      hint: r.optString('hint'),
    );
  }

  /// `UPPER_SNAKE` code (`UNCONFIRMED`).
  final String code;
  final String label;
  final ValueOutcome outcome;
  final String? hint;
}

/// One page of a server-side list (`{items, total}`).
class Paged<T> {
  const Paged({required this.items, required this.total});

  final List<T> items;
  final int total;

  bool get hasMore => items.length < total;
}

/// One GL entry of `doc.movements.get`.
class GlMovement {
  const GlMovement({
    required this.lineNo,
    required this.source,
    required this.date,
    required this.dr,
    this.drName = '',
    this.drSub = const [],
    this.drSubIds = const [],
    required this.cr,
    this.crName = '',
    this.crSub = const [],
    this.crSubIds = const [],
    required this.amount,
    this.qty,
    this.curAmount,
    this.currency,
    this.content = '',
    this.explains,
    this.sourceLabel = '',
    this.origin,
    this.originName = '',
    this.drAnalytics = const [],
    this.crAnalytics = const [],
    this.originAnalytics = const [],
  });

  factory GlMovement.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return GlMovement(
      lineNo: r.intOr('lineNo', 0),
      source: r.stringOr('source', 'primary'),
      sourceLabel: r.stringOr('sourceLabel', ''),
      date: r.stringOr('date', ''),
      dr: r.stringOr('dr', ''),
      drName: r.stringOr(r'dr$', ''),
      drSub: _names(json[r'drSub$']),
      drSubIds: _ids(json['drSub']),
      cr: r.stringOr('cr', ''),
      crName: r.stringOr(r'cr$', ''),
      crSub: _names(json[r'crSub$']),
      crSubIds: _ids(json['crSub']),
      amount: r.optDecimal('amount') ?? '0',
      qty: r.optDecimal('qty'),
      curAmount: r.optDecimal('curAmount'),
      currency: r.optString('currency'),
      content: r.stringOr('content', ''),
      explains: r.optString('explains'),
      origin: r.optString('origin'),
      originName: r.stringOr(r'origin$', ''),
      drAnalytics: [
        for (final v in r.mapList('drAnalytics')) SideAnalytic.fromJson(v),
      ],
      originAnalytics: [
        for (final v in r.mapList('originAnalytics')) SideAnalytic.fromJson(v),
      ],
      crAnalytics: [
        for (final v in r.mapList('crAnalytics')) SideAnalytic.fromJson(v),
      ],
    );
  }

  /// Subconto names; a missing name stays `''`, so the names keep the positions
  /// of [_ids].
  static List<String> _names(Object? json) => [
    if (json is List)
      for (final v in json) v?.toString() ?? '',
  ];

  /// Subconto ids; an empty position stays `null` so that `sub2` keeps its
  /// place when `sub1` is blank.
  static List<String?> _ids(Object? json) => [
    if (json is List)
      for (final v in json)
        v == null || v.toString().isEmpty ? null : v.toString(),
  ];

  final int lineNo;
  final String source;

  /// The «Джерело» of the entry in the accountant's words («Документ», «Курсова
  /// різниця»), shown in the «Джерело» column of the «Дт/Кт» panel.
  final String sourceLabel;
  final String date;
  final String dr;

  /// Name of the debit account (`dr$`).
  final String drName;

  /// Names of the debit subconto (`drSub$`).
  final List<String> drSub;

  /// Ids of the debit subconto (`drSub`), for the drill-down to the account
  /// card.
  final List<String?> drSubIds;
  final String cr;
  final String crName;
  final List<String> crSub;
  final List<String?> crSubIds;
  final String amount;
  final String? qty;
  final String? curAmount;

  /// The currency code of [curAmount] (`USD`); `null` for hryvnias.
  final String? currency;
  final String content;

  /// The address of the calculated number the amount comes from (`total:total`,
  /// `field:taxes/0/pdfo`), explained by `doc.explanation.get {id, subject}`;
  /// `null` if the amount has none.
  final String? explains;

  /// For an entry on class 8, the expense account by function (23 / 91–94) it
  /// belongs to (`origin`): month closing writes the expense off to it; `null`
  /// for an ordinary entry.
  final String? origin;

  /// The name of [origin] (`origin$`).
  final String originName;

  /// The analytics R of the debit: its cost object, then its dimensions; empty
  /// if none.
  final List<SideAnalytic> drAnalytics;

  /// The analytics R of the credit; see [drAnalytics].
  final List<SideAnalytic> crAnalytics;

  /// The analytics R of the function account [origin]: an expense by
  /// element on class 8 keeps the cost object and the dimensions of the
  /// function account there; see [drAnalytics].
  final List<SideAnalytic> originAnalytics;
}

/// Column of a register movements table (`dims` / `resources` of the
/// register definition).
class RegisterColumn {
  const RegisterColumn({
    required this.name,
    required this.label,
    this.kind,
    this.isDimension = true,
    this.refType,
    this.basisPoints = false,
    this.currencyOf,
  });

  final String name;
  final String label;

  /// For an amount in a currency, the dimension that gives its currency: a code
  /// dimension (`currency`) or an object with a currency (`contract`, whose
  /// code is in the row as `contract$currency`); `null` for hryvnias.
  final String? currencyOf;

  /// An integer resource that is a rate in basis points (`2000` = 20 %).
  final bool basisPoints;

  /// The catalog type (or `document`) of a reference dimension, used by the
  /// panel to open the object's card. [anyCatalog] means an item of any
  /// catalog, whose type each row names in `<dim>$type` ([catalogTypeIn]).
  final String? refType;

  /// `refType` of a dimension whose values are items of any catalog (the
  /// bank account or cash desk of `cash.account`).
  static const anyCatalog = 'catalog';

  /// The catalog type of this reference dimension's item in [row]: the type
  /// itself, or for [anyCatalog] the type the row names (`<dim>$type`); `null`
  /// if the row does not say which catalog.
  String? catalogTypeIn(Map<String, Object?> row) {
    final type = refType;
    if (type == null || type.isEmpty) return null;
    if (type != anyCatalog) return type;
    final named = row['$name\$type']?.toString();
    return named == null || named.isEmpty ? null : named;
  }

  /// Resource kind: `amount`, `qty` or `int`; `null` for dimensions.
  final String? kind;
  final bool isDimension;
}

class RegisterMovements {
  const RegisterMovements({
    required this.register,
    required this.label,
    this.rows = const [],
    this.dims = const [],
    this.resources = const [],
  });

  factory RegisterMovements.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final register = r.requireString('register');
    RegisterColumn col(JsonMap m, {required bool dim}) {
      final c = JsonReader(m);
      final name = c.requireString('name');
      return RegisterColumn(
        name: name,
        label: c.stringOr('label', name),
        kind: dim ? null : c.optString('kind'),
        isDimension: dim,
        refType: dim ? c.optString('refType') : null,
        basisPoints: !dim && c.boolOr('basisPoints', false),
        currencyOf: dim ? null : c.optString('currencyOf'),
      );
    }

    return RegisterMovements(
      register: register,
      label: r.stringOr('label', register),
      rows: r.mapList('rows'),
      dims: [for (final d in r.mapList('dims')) col(d, dim: true)],
      resources: [for (final d in r.mapList('resources')) col(d, dim: false)],
    );
  }

  final String register;
  final String label;
  final List<JsonMap> rows;
  final List<RegisterColumn> dims;
  final List<RegisterColumn> resources;

  /// Column keys in first-seen order; representation keys (`x$`) replace
  /// their raw id counterparts. Used when the server sends no definition.
  List<String> get columns {
    final keys = <String>[];
    for (final row in rows) {
      for (final k in row.keys) {
        if (!keys.contains(k)) keys.add(k);
      }
    }
    return [
      for (final k in keys)
        if (!(keys.contains('$k\$'))) k,
    ];
  }
}

class DocMovements {
  const DocMovements({
    this.gl = const [],
    this.registers = const [],
    this.glTotal,
  });

  factory DocMovements.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final total = r.optMap('glTotal');
    return DocMovements(
      gl: [for (final g in r.mapList('gl')) GlMovement.fromJson(g)],
      registers: [
        for (final g in r.mapList('registers')) RegisterMovements.fromJson(g),
      ],
      glTotal: total == null ? null : GlTotal.fromJson(total),
    );
  }

  final List<GlMovement> gl;
  final List<RegisterMovements> registers;

  /// The total of [gl] as the server adds it up (`glTotal` of
  /// `doc.movements.get`, the client adds no amounts).
  final GlTotal? glTotal;

  bool get isEmpty => gl.isEmpty && registers.every((r) => r.rows.isEmpty);
}

/// The total of a document's entries (`glTotal` of `doc.movements.get`).
class GlTotal {
  const GlTotal({
    required this.amount,
    this.qty,
    this.curAmount,
    this.currency,
  });

  factory GlTotal.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return GlTotal(
      amount: r.stringOr('amount', '0'),
      qty: r.optString('qty'),
      curAmount: r.optString('curAmount'),
      currency: r.optString('currency'),
    );
  }

  /// The sum of the amounts of all the entries, UAH.
  final String amount;

  /// The total quantity of the entries that have one; `null` if none does.
  final String? qty;

  /// The total in the currency, if all entries in a currency use the same one
  /// ([currency]); `null` if there are none or several currencies.
  final String? curAmount;
  final String? currency;
}

/// How a document in «Пов'язані документи» refers to the one above it
/// (`RelatedNode.link`): the kind of the link and the field it is in.
class RelatedLink {
  const RelatedLink({
    required this.kind,
    this.field,
    this.fieldLabel,
    this.also = const [],
  });

  /// `null` when the server names a kind this client does not know (a
  /// newer server, `parseWire`): the row shows no link.
  static RelatedLink? fromJson(JsonMap? json) {
    if (json == null) return null;
    final r = JsonReader(json);
    final kind = LinkKind.parse(r.optString('kind'));
    if (kind == null) return null;
    return RelatedLink(
      kind: kind,
      field: r.optString('field'),
      fieldLabel: r.optString('fieldLabel'),
      also: [for (final w in r.stringList('also')) ?LinkKind.parse(w)],
    );
  }

  /// The most specific link kind between this pair of documents.
  final LinkKind kind;

  /// The camelCase JSON key of the referring document's field (`invoice`,
  /// `sourceDocuments`; for a field of a table part, its own key without the
  /// table); `null` for the document's own «на підставі» link.
  final String? field;

  /// The name of that field («Рахунок на оплату»).
  final String? fieldLabel;

  /// The other, less specific link kinds of the same pair (the server always
  /// sends the list, empty if there are none).
  final List<LinkKind> also;

  /// Whether the pair is linked by [k] (the main kind or one of [also]).
  bool has(LinkKind k) => kind == k || also.contains(k);
}

/// A group of documents under a «Пов'язані документи» document: by link kind
/// («Оплати»), or the documents that settled its debt by the settlement order
/// under the contract without being linked to it («За розрахунками»).
sealed class RelatedGroup {
  const RelatedGroup();

  /// The group of [node] under its parent; `null` if neither applies (an older
  /// server, a kind this client does not know).
  static RelatedGroup? of(RelatedNode node) {
    if (node.settlement != null) return const SettlementGroup();
    if (node.link case final link?) return LinkGroup(link.kind);
    return null;
  }

  static RelatedGroup? fromJson(JsonMap json) {
    final r = JsonReader(json);
    if (r.boolOr('settlement', false)) return const SettlementGroup();
    return switch (LinkKind.parse(r.optString('kind'))) {
      final k? => LinkGroup(k),
      null => null,
    };
  }

  /// The name of the group row: «Оплати», «За розрахунками».
  String get label => switch (this) {
    LinkGroup(:final kind) => kind.groupLabel,
    SettlementGroup() => 'За розрахунками',
  };

  /// The group in `links.group.list`: `{kind}` or `{settlement: true}`.
  JsonMap toJson() => switch (this) {
    LinkGroup(:final kind) => {'kind': kind.wire},
    SettlementGroup() => {'settlement': true},
  };
}

final class LinkGroup extends RelatedGroup {
  const LinkGroup(this.kind);
  final LinkKind kind;

  @override
  bool operator ==(Object other) => other is LinkGroup && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

final class SettlementGroup extends RelatedGroup {
  const SettlementGroup();

  @override
  bool operator ==(Object other) => other is SettlementGroup;

  @override
  int get hashCode => (SettlementGroup).hashCode;
}

/// A group of documents under a node, truncated to its first ones: [count] more
/// documents the user may read (`RelatedNode.more`).
class RelatedMore {
  const RelatedMore({required this.group, required this.count});
  final RelatedGroup group;
  final int count;
}

/// «Оплачено X з Y» of an invoice for payment: the server's `InvoicePayments`,
/// the same rule as in «Рахунки покупцям без оплати», in the currency of the
/// node. The client calculates nothing.
class RelatedPayment {
  const RelatedPayment({required this.paid, required this.total});

  static RelatedPayment? fromJson(JsonMap? json) {
    if (json == null) return null;
    final r = JsonReader(json);
    final paid = r.optDecimal('paid');
    final total = r.optDecimal('total');
    if (paid == null || total == null) return null;
    return RelatedPayment(paid: paid, total: total);
  }

  final String paid;
  final String total;
}

/// A node of «Пов'язані документи», the tree of subordination (`links.get`):
/// what the journal says about the document, and how it refers to the document
/// above it.
class RelatedNode {
  const RelatedNode({
    required this.id,
    required this.type,
    required this.number,
    required this.date,
    required this.status,
    this.typeLabel,
    this.deletionMark = false,
    this.total,
    this.currency,
    this.counterparty,
    this.employees = false,
    this.current = false,
    this.link,
    this.settlement,
    this.payment,
    this.repeatOf,
    this.damaged = const [],
    this.more = const [],
    this.children = const [],
  });

  factory RelatedNode.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RelatedNode(
      id: r.requireString('id'),
      type: r.stringOr('type', ''),
      typeLabel: r.optString('typeLabel'),
      number: r.stringOr('number', ''),
      date: r.stringOr('date', ''),
      status: DocStatus.parse(r.optString('status')) ?? DocStatus.draft,
      deletionMark: r.boolOr('deletionMark', false),
      total: r.optDecimal('total'),
      currency: r.optString('currency'),
      // As a row of the journal: a payroll document without a counterparty
      // names the employees it concerns.
      counterparty: r.optString(r'counterparty$') ?? r.optString(r'party$'),
      employees:
          r.optString(r'counterparty$') == null &&
          r.optString(r'party$') != null,
      current: r.boolOr('current', false),
      link: RelatedLink.fromJson(r.optMap('link')),
      settlement: r.optMap('settlement') == null
          ? null
          : JsonReader(r.mapOr('settlement')).optDecimal('amount'),
      payment: RelatedPayment.fromJson(r.optMap('payment')),
      repeatOf: r.optString('repeatOf'),
      damaged: r.notices('damaged'),
      more: [
        for (final m in r.mapList('more'))
          if ((RelatedGroup.fromJson(m), JsonReader(m).intOr('count', 0))
              case (final g?, final n) when n > 0)
            RelatedMore(group: g, count: n),
      ],
      children: [
        for (final c in r.mapList('children')) RelatedNode.fromJson(c),
      ],
    );
  }

  final String id;
  final String type;

  /// The type name as the server gives it; `null` with an older server.
  final String? typeLabel;
  final String number;
  final String date;
  final DocStatus status;
  final bool deletionMark;

  /// The total with the journal's sign; `null` if none (an older server, a
  /// document without a total).
  final String? total;

  /// The foreign currency code of [total]; `null` for hryvnias.
  final String? currency;

  /// The name of the deal party, or of the employees ([employees]).
  final String? counterparty;
  final bool employees;

  /// Whether this is the requested document (true for each of its occurrences,
  /// repeats included).
  final bool current;

  /// How this document refers to the one above it; `null` for a root, a «За
  /// розрахунками» document ([settlement]) or a kind this client does not know.
  final RelatedLink? link;

  /// How much of the upper document's debt this one settled, by the settlement
  /// order under the contract, without being linked to it. Such a document is
  /// in the «За розрахунками» group, and the amount changes when a document is
  /// posted again back in time.
  final String? settlement;

  /// «Оплачено X з Y» of an invoice for payment.
  final RelatedPayment? payment;

  /// Set if the document is already shown above (under another document): this
  /// occurrence has no children. The first occurrence is the first node with
  /// the same [id] and no [repeatOf], top to bottom
  /// (`RelatedForest.firstShow`).
  final String? repeatOf;

  /// The damaged stored values of the document (`damaged`, as in a row of the
  /// journal), which the node reports in its state.
  final List<ServerNotice> damaged;

  /// The groups of [children] the server truncated to their first documents.
  final List<RelatedMore> more;
  final List<RelatedNode> children;

  bool get isRepeat => repeatOf != null;

  /// A copy with these [children] and [more] replacing its own, for the
  /// documents of a group loaded by «ще N…» (`links.group.list`).
  RelatedNode withChildren(
    List<RelatedNode> children,
    List<RelatedMore> more,
  ) => RelatedNode(
    id: id,
    type: type,
    typeLabel: typeLabel,
    number: number,
    date: date,
    status: status,
    deletionMark: deletionMark,
    total: total,
    currency: currency,
    counterparty: counterparty,
    employees: employees,
    current: current,
    link: link,
    settlement: settlement,
    payment: payment,
    repeatOf: repeatOf,
    more: more,
    children: children,
  );

  /// This node and every node under it, top to bottom.
  Iterable<RelatedNode> get all sync* {
    yield this;
    for (final c in children) {
      yield* c.all;
    }
  }

  /// The first show of the document [id] in this tree (not a repeat), or
  /// `null`.
  RelatedNode? find(String id) {
    for (final n in all) {
      if (n.id == id && !n.isRepeat) return n;
    }
    return null;
  }
}

/// The «Пов'язані документи» of a document (`links.get`): the trees from every
/// topmost document the requested one comes from, by every kind of link. A
/// document under several documents is shown under each; the occurrences after
/// the first are repeats ([RelatedNode.repeatOf]).
class RelatedForest {
  const RelatedForest(this.roots);

  /// `{roots}` of `links.get`.
  factory RelatedForest.fromJson(JsonMap json) {
    final r = JsonReader(json);
    if (!r.has('roots')) {
      throw const FormatException('Відсутнє обов\'язкове поле «roots»');
    }
    return RelatedForest([
      for (final j in r.mapList('roots')) RelatedNode.fromJson(j),
    ]);
  }

  final List<RelatedNode> roots;

  /// Every node, root by root, top to bottom.
  Iterable<RelatedNode> get all sync* {
    for (final r in roots) {
      yield* r.all;
    }
  }

  /// The first show of the document [id] (not a repeat), or `null`.
  RelatedNode? find(String id) {
    for (final n in all) {
      if (n.id == id && !n.isRepeat) return n;
    }
    return null;
  }

  /// Whether the requested document stands alone: nothing refers to it, and it
  /// refers to nothing.
  bool get isAlone =>
      roots.every((r) => r.children.isEmpty && r.more.isEmpty) &&
      roots.length <= 1;
}

/// The next documents of a group cut by the server (`links.group.list`):
/// up to 20, and how many are left after them.
class RelatedPage {
  const RelatedPage({required this.children, required this.more});

  factory RelatedPage.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RelatedPage(
      children: [
        for (final c in r.mapList('children')) RelatedNode.fromJson(c),
      ],
      more: r.intOr('more', 0),
    );
  }

  final List<RelatedNode> children;
  final int more;
}

class DocVersion {
  const DocVersion({
    required this.version,
    required this.action,
    required this.status,
    required this.changedAt,
    this.userId,
    this.userName,
    this.serverActionLabel,
    this.contentChanged = true,
    this.restoredFrom,
    this.summary,
  });

  factory DocVersion.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final user = r.optMap('user');
    return DocVersion(
      version: r.intOr('version', 0),
      action: r.stringOr('action', ''),
      status: DocStatus.parse(r.optString('status')) ?? DocStatus.draft,
      changedAt: r.stringOr('changedAt', ''),
      userId: user == null ? null : JsonReader(user).optString('id'),
      userName: user == null ? null : JsonReader(user).optString('name'),
      serverActionLabel: r.optString('actionLabel'),
      contentChanged: r.boolOr('contentChanged', true),
      restoredFrom: r.optInt('restoredFrom'),
      summary: r.optMap('summary'),
    );
  }

  final int version;
  final String action;
  final DocStatus status;
  final String changedAt;

  /// The author of the version; `null` for «Система» or an older server.
  final String? userId;
  final String? userName;

  /// `actionLabel` of the server («Відновлено з версії 2»).
  final String? serverActionLabel;

  /// `false` for a re-posting without changes.
  final bool contentChanged;
  final int? restoredFrom;

  /// `{"fields": …, "tables": {…}}`.
  final JsonMap? summary;

  String get actionLabel => switch (DocVersionAction.parse(action)) {
    DocVersionAction.save => 'Записано',
    DocVersionAction.post => 'Проведено',
    DocVersionAction.unpost => 'Проведення скасовано',
    DocVersionAction.markDeleted => 'Позначено на вилучення',
    DocVersionAction.unmarkDeleted => 'Знято позначку на вилучення',
    null => action,
  };
}

/// A value of analytics R on one side of an entry (`drAnalytics` /
/// `crAnalytics` of `doc.movements.get`): the cost object of that side or a
/// dimension of its set, with the names of its type and value.
class SideAnalytic {
  const SideAnalytic({
    required this.type,
    required this.typeName,
    required this.value,
    required this.valueName,
    this.costObject = false,
  });

  factory SideAnalytic.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SideAnalytic(
      type: r.stringOr('analyticType', ''),
      typeName: r.stringOr(r'analyticType$', ''),
      value: r.stringOr('value', ''),
      valueName: r.stringOr(r'value$', ''),
      costObject: r.boolOr('costObject', false),
    );
  }

  final String type;
  final String typeName;
  final String value;
  final String valueName;

  /// The value is the cost object of the side.
  final bool costObject;

  /// «об'єкт витрат «Альфа»» or «Напрям = Мобільні».
  String get text =>
      costObject ? 'об\'єкт витрат «$valueName»' : '$typeName = $valueName';
}
