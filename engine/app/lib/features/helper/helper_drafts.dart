import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api/ledger_api.dart';
import '../../core/format/decimal.dart';
import '../../core/format/formatters.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/screen_edits.dart';
import '../../core/ui/data_display.dart';
import '../../shell/screen_context.dart';
import '../documents/document_totals.dart';
import '../documents/prepared_document.dart';

/// A name and a value of a draft, as the person reads them.
typedef DraftLine = ({String label, String value});

/// A document the helper has filled in: what it put where. It is saved nowhere.
/// The person opens it as a form, checks it and saves it, or closes the form
/// and nothing has happened.
@immutable
final class HelperDraft {
  const HelperDraft({
    required this.type,
    required this.label,
    required this.header,
    this.tables = const [],
    this.totals = const [],
    this.warnings = const [],
    this.body = const {},
    this.target,
    this.edits = const [],
    this.stamp,
  });

  /// The code of the type of the document, and its name.
  final String type;
  final String label;

  /// What the helper filled in.
  final List<DraftLine> header;

  /// The rows it added to each table part: the name of a row and the rest of
  /// it.
  final List<({String label, List<DraftLine> rows})> tables;

  /// The sums the program counted.
  final List<DraftLine> totals;

  /// What the program says of it.
  final List<String> warnings;

  /// A new document: the body its form starts from.
  final JsonMap body;

  /// The document that is open on the screen: [edits] go into its form.
  final ScreenEditTarget? target;
  final List<ScreenEdit> edits;

  /// The stamp of the form when the draft was made, if it changes rows that were
  /// there: they may be others by now.
  final String? stamp;

  bool get isNew => target == null;
}

/// The drafts the person has already put into a form: a second time the rows
/// would be there twice.
final helperUsedDraftsProvider =
    NotifierProvider<HelperUsedDrafts, Set<HelperDraft>>(HelperUsedDrafts.new);

class HelperUsedDrafts extends Notifier<Set<HelperDraft>> {
  @override
  Set<HelperDraft> build() => Set.identity();

  void add(HelperDraft draft) => state = Set.identity()
    ..addAll(state)
    ..add(draft);
}

/// What a draft is made with.
typedef DraftDesk = ({
  /// The API with the token that only reads.
  LedgerApi api,
  Future<List<DocumentTypeMeta>> Function() types,

  /// The organization a new document is of.
  String? org,

  /// What is on the screen now.
  ScreenObject? open,
});

/// Makes a draft from the [arguments] of the tool `draft` (hosting/helper,
/// `tools.rs`): `{type, open?, date?, basedOn?, comment?, header?, tables?}`.
///
/// The program checks it as a form would: unknown fields and values of a wrong
/// shape are refused, the server fills in what depends on the values and counts
/// the sums (`doc.recalculate`, which saves nothing). The answer is for the
/// model: what came out, what is missing. When something was not taken, there is
/// no draft, and the model corrects itself.
Future<({HelperDraft? draft, Object answer})> makeDraft(
  JsonMap arguments,
  DraftDesk desk,
) async {
  ({HelperDraft? draft, Object answer}) refuse(Object answer) =>
      (draft: null, answer: answer);
  final code = arguments['type'];
  final types = await desk.types();
  final meta = types.where((t) => t.code == code).firstOrNull;
  if (meta == null) {
    return refuse(
      'Виду документа «$code» немає. Код знайдіть через api.search {query, '
      'kinds: ["DOCUMENT_TYPE"]} або meta.documentTypes.',
    );
  }
  final given = _detailsOut(arguments);
  if (arguments['open'] == true) return _intoOpen(given, meta, desk);

  final org = desk.org;
  if (org == null) return refuse('У базі ще немає організації.');
  String? text(String key) => switch (given[key]) {
    final String s when s.trim().isNotEmpty => s.trim(),
    _ => null,
  };
  final parts = preparedDocumentParts(meta, {
    'header': ?given['header'],
    'tables': ?given['tables'],
  });
  if (parts.notAccepted.isNotEmpty) {
    return refuse({'shown': false, 'notAccepted': parts.notAccepted});
  }
  final blank = await desk.api.docNew(
    meta.code,
    org,
    date: text('date'),
    basedOn: text('basedOn'),
  );
  final filled = await desk.api.docRecalc(
    blank.copyWith(
      comment: text('comment'),
      header: {
        for (final e in blank.header.entries)
          if (!parts.header.containsKey(e.key.split(r'$').first))
            e.key: e.value,
        ...parts.header,
      },
      tables: {...blank.tables, ...parts.tables},
    ),
    changed: parts.changed,
  );
  final named = await namePreparedRefs(desk.api, filled, parts.refs);
  if (named != null && named.$2.isNotEmpty) {
    return refuse({'shown': false, 'notAccepted': named.$2});
  }
  final doc = named?.$1 ?? filled;
  final based = text('basedOn') != null;
  final draft = _draft(
    doc,
    meta,
    // A document based on another shows all it took from it.
    header: based ? doc.header.keys.toSet() : parts.header.keys.toSet(),
    rows: {
      for (final e in doc.tables.entries)
        if (based || parts.tables.containsKey(e.key))
          e.key: (from: 0, fields: _fieldsOf(parts.tables[e.key])),
    },
    before: [
      (label: 'Дата', value: Fmt.date(doc.date)),
      if (doc.comment.isNotEmpty && text('comment') != null)
        (label: 'Коментар', value: doc.comment),
    ],
    body: {
      'type': meta.code,
      'org': org,
      'date': doc.date,
      'comment': ?text('comment'),
      if (based) ...{
        'basedOn': text('basedOn'),
        'header': doc.toJson()['header'],
        'tables': doc.toJson()['tables'],
      } else ...{
        'header': parts.header,
        'tables': parts.tables,
      },
    },
  );
  return (draft: draft, answer: _answer(doc, meta));
}

/// The date and the comment are details of a document, not fields of its header:
/// taken out of the header when the model puts them there.
JsonMap _detailsOut(JsonMap arguments) {
  final header = arguments['header'];
  if (header is! Map) return arguments;
  const details = ['date', 'comment'];
  final rest = asJsonMap(header);
  return {
    for (final d in details) d: ?rest[d],
    ...arguments,
    'header': {
      for (final e in rest.entries)
        if (!details.contains(e.key)) e.key: e.value,
    },
  };
}

/// The values of [arguments] for the form that is open on the screen. The form
/// itself checks them once more when the person puts them in
/// (`applyDocumentEdits`).
Future<({HelperDraft? draft, Object answer})> _intoOpen(
  JsonMap arguments,
  DocumentTypeMeta meta,
  DraftDesk desk,
) async {
  ({HelperDraft? draft, Object answer}) refuse(Object answer) =>
      (draft: null, answer: answer);
  final open = desk.open;
  final body = open?.body;
  if (open == null ||
      body == null ||
      open.kind != ScreenObjectKind.document ||
      open.type != meta.code) {
    return refuse(
      'На екрані немає документа виду «${meta.label}». Без open це буде новий '
      'документ.',
    );
  }
  if (open.posted) {
    return refuse(
      'Документ на екрані проведений, його форму не змінюють. Поясніть людині, '
      'як його виправити.',
    );
  }
  final header = switch (arguments['header']) {
    final Map<Object?, Object?> h => asJsonMap(h),
    _ => const <String, Object?>{},
  };
  final values = <String, Object?>{}, cells = <String, Object?>{};
  for (final e in header.entries) {
    (e.key.contains('[') ? cells : values)[e.key] = e.value;
  }
  final parts = preparedDocumentParts(meta, {
    'header': values,
    'tables': ?arguments['tables'],
  });
  final notAccepted = [...parts.notAccepted];
  var doc = Document.fromJson(body);
  final edits = <ScreenEdit>[];
  final changed = <String>[];
  if (arguments['date'] case final String date when date.trim().isNotEmpty) {
    doc = doc.copyWith(date: date.trim());
    edits.add(ScreenEdit.set('date', date.trim()));
    changed.add('date');
  }
  if (arguments['comment'] case final String c when c.trim().isNotEmpty) {
    doc = doc.copyWith(comment: c.trim());
    edits.add(ScreenEdit.set('comment', c.trim()));
  }
  for (final e in parts.header.entries) {
    doc = doc.withHeaderValue(e.key, e.value);
    edits.add(ScreenEdit.set(e.key, e.value));
    changed.add(e.key);
  }
  final touched = <String, ({int from, Set<String> fields})>{};
  for (final e in cells.entries) {
    final at = parseScreenEditPath(e.key);
    final table = at?.table, row = at?.row, field = at?.field;
    final known =
        table != null &&
        row != null &&
        (meta.table(table)?.fields.any((f) => f.name == field) ?? false) &&
        row < doc.rows(table).length;
    if (!known) {
      notAccepted.add('Клітинки «${e.key}» у документі немає');
      continue;
    }
    doc = doc.withCell(table, row, field!, e.value);
    edits.add(ScreenEdit.set(e.key, e.value));
    changed.add(e.key);
    final before = touched[table];
    touched[table] = (
      from: before == null || row < before.from ? row : before.from,
      fields: {...?before?.fields, field},
    );
  }
  for (final e in parts.tables.entries) {
    final from = doc.rows(e.key).length;
    for (final (i, row) in e.value.indexed) {
      doc = doc.withRowInserted(e.key, from + i, row);
      edits.add(ScreenEdit.addRow(e.key, row));
      changed.addAll([for (final k in row.keys) '${e.key}[${from + i}].$k']);
    }
    final before = touched[e.key];
    touched[e.key] = (
      from: before?.from ?? from,
      fields: {...?before?.fields, ..._fieldsOf(e.value)},
    );
  }
  if (notAccepted.isNotEmpty) {
    return refuse({'shown': false, 'notAccepted': notAccepted});
  }
  if (edits.isEmpty) return refuse('Не вказано, що заповнити.');
  final answer = await desk.api.docRecalc(doc, changed: changed);
  return (
    draft: _draft(
      answer,
      meta,
      header: parts.header.keys.toSet(),
      rows: touched,
      before: [
        if (changed.contains('date'))
          (label: 'Дата', value: Fmt.date(answer.date)),
        if (edits.any((e) => e.path == 'comment'))
          (label: 'Коментар', value: answer.comment),
      ],
      target: ScreenEditTarget(
        kind: open.kind.name,
        type: open.type,
        id: open.id,
      ),
      edits: edits,
      stamp: cells.isEmpty ? null : open.stamp,
    ),
    answer: _answer(answer, meta),
  );
}

Set<String> _fieldsOf(List<JsonMap>? rows) => {
  for (final r in rows ?? const <JsonMap>[]) ...r.keys,
};

HelperDraft _draft(
  Document doc,
  DocumentTypeMeta meta, {
  required Set<String> header,
  required Map<String, ({int from, Set<String> fields})> rows,
  required List<DraftLine> before,
  JsonMap body = const {},
  ScreenEditTarget? target,
  List<ScreenEdit> edits = const [],
  String? stamp,
}) {
  final tables = <({String label, List<DraftLine> rows})>[];
  for (final t in meta.tables) {
    final shown = rows[t.name];
    if (shown == null) continue;
    final all = doc.rows(t.name).skip(shown.from).toList();
    if (all.isEmpty) continue;
    tables.add((
      label: t.label,
      rows: [for (final r in all) _row(t, r, shown.fields)],
    ));
  }
  return HelperDraft(
    type: meta.code,
    label: meta.label,
    header: List.unmodifiable([
      ...before,
      for (final f in meta.fields)
        if (header.contains(f.name) && !f.service)
          if (displayFieldValue(f, doc.header) case final v when v.isNotEmpty)
            (label: f.label, value: v),
    ]),
    tables: List.unmodifiable(tables),
    totals: List.unmodifiable([
      for (final t in documentTotals(doc, meta: meta))
        (label: t.label, value: t.text),
    ]),
    warnings: List.unmodifiable({
      for (final w in [...doc.choiceNotices, ...doc.warnings]) w.message,
    }),
    body: body,
    target: target,
    edits: List.unmodifiable(edits),
    stamp: stamp,
  );
}

/// A row in one line: what it is of, then what was filled in.
DraftLine _row(TableMeta table, JsonMap row, Set<String> fields) {
  final filled = [
    for (final f in table.fields)
      if (fields.isEmpty ? f.required : fields.contains(f.name))
        if (_cell(f, row) case final v when v.isNotEmpty) (f, v),
  ];
  final name = filled.where((e) => e.$1.kind == FieldKind.ref).firstOrNull;
  return (
    label: name?.$2 ?? '',
    value: [
      for (final e in filled)
        if (e != name) '${e.$1.label} ${e.$2}',
    ].join(', '),
  );
}

/// A quantity and a price in a sentence need no zeros that keep a column of a
/// grid in line: «10», «480,00».
String _cell(FieldMeta field, JsonMap row) {
  final price = field.kind == FieldKind.price;
  final number = price || field.kind == FieldKind.qty
      ? Decimal.tryParse('${row[field.name]}')?.normalize()
      : null;
  if (number == null) return displayFieldValue(field, row);
  return price && number.scale < 2
      ? Fmt.amount(number.toString())
      : Fmt.decimal(number.toString());
}

/// What the model is told of a draft that was made.
JsonMap _answer(Document doc, DocumentTypeMeta meta) {
  bool empty(Object? v) => v == null || v == '';
  return {
    'shown': true,
    'header': doc.header,
    'tables': {
      for (final e in doc.tables.entries)
        if (e.value.isNotEmpty) e.key: e.value,
    },
    'totals': doc.totals,
    'missing': [
      for (final f in meta.fields)
        if (f.required && !f.computed && empty(doc.header[f.name])) f.label,
      for (final t in meta.tables)
        for (final (i, r) in doc.rows(t.name).indexed)
          for (final f in t.fields)
            if (f.required && !f.computed && empty(r[f.name]))
              '${t.label}, рядок ${i + 1}: ${f.label}',
    ],
    'warnings': [
      for (final w in [...doc.choiceNotices, ...doc.warnings]) w.message,
    ],
  };
}
