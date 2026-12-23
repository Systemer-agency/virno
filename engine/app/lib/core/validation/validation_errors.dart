/// The single adapter for validation errors (error 1001): forms, dialogs and
/// builders read the field messages of a failed call only through
/// [ValidationErrors].
///
/// It understands both shapes of `error.data.messages[]`:
/// * the first one, `{field, message}` with a path such as `counterparty`,
///   `goods[2].qty`, `data.edrpou`;
/// * the details of LIVR 3: `code`, `rule`, `params` and `pointer`, a JSON
///   Pointer (RFC 6901) of the value: `/header/counterparty`,
///   `/tables/goods/2/qty`, `/data/edrpou`.
///
/// Errors the client finds itself (`clientValidationError`) have the same shape
/// and go the same way.
library;

import '../json.dart';
import '../models/analytics_block.dart';
import '../models/meta.dart';
import '../rpc/rpc_exception.dart';

/// What the paths of the messages address.
enum ValidationForm {
  /// A document (`doc.save`, `doc.recalculate`, form commands, `doc.post`…):
  /// `/header/<field>`, `/tables/<table>/<row>/<field>`, `/date`; paths
  /// `<field>`, `header.<field>`, `<table>[<row>].<field>`.
  document,

  /// A catalog item (`catalog.save`): `/data/<field>`, `/name`,
  /// `/data/<table>/<row>/<field>`; paths `data.<field>`, `name`.
  catalogItem,

  /// The params of any other method: paths as they are (`codes[1].kind`).
  params,
}

/// One message of a validation error with its place in the form.
class ValidationError {
  const ValidationError({
    required this.message,
    this.field,
    this.code,
    this.rule,
    this.params,
    this.pointer,
    this.path = const [],
  });

  /// Human-readable Ukrainian text.
  final String message;

  /// The path as the server sent it (`goods[2].qty`, `data.edrpou`); `null`
  /// or empty for a message about the whole object.
  final String? field;

  /// Error code: a LIVR code (`REQUIRED`, `TOO_LONG`, `WRONG_IBAN`), a code
  /// of the engine's checks or `BUSINESS_RULE`; `null` in the first shape.
  final String? code;

  /// The LIVR rule that failed (`required`, `max_length`); `null` if unknown.
  final String? rule;

  /// The arguments of the rule (`12` of `{"max_length": 12}`); `null` if none.
  final Object? params;

  /// JSON Pointer of the value as the server sent it.
  final String? pointer;

  /// Location in the form without the envelope (`header`, `tables`, `data`):
  /// names (`String`) and row indexes (`int`), as in `[counterparty]` or
  /// `[goods, 2, qty]`. Empty for a message about the whole object.
  final List<Object> path;

  /// The path in the notation of the forms: `counterparty`, `goods[2].qty`,
  /// `terms.rate`; empty for a message about the whole object.
  String get key => keyOf(path);

  /// The path in the server's notation, with the envelope (`data.edrpou`,
  /// `draft.bankAccounts[0].iban`): [field] as received, or [key] for a message
  /// that came with a pointer only; `null` for a message about the whole
  /// object.
  String? get fieldPath => switch (field) {
    final f? when f.isNotEmpty => f,
    _ => key.isEmpty ? null : key,
  };

  /// Whether the message is not addressed to any field, so it goes to the
  /// banner of the form.
  bool get isGeneral => path.isEmpty;

  bool get _inRow => path.length >= 2 && path[0] is String && path[1] is int;

  /// Table part of an error in a row (`goods[2].qty`, `goods[2]`).
  String? get table => _inRow ? path[0] as String : null;

  /// Zero-based row of an error in a table part.
  int? get row => _inRow ? path[1] as int : null;

  /// Field of the row (`qty`); `null` for an error of the row as a whole.
  String? get column =>
      _inRow && path.length > 2 ? keyOf(path.sublist(2)) : null;

  /// Addressed to one cell of a table part.
  bool get isCell => column != null;

  /// Header / card field (`counterparty`, `date`, `terms.rate`); `null` for
  /// an error in a table part or about the whole object.
  String? get headerField => path.isEmpty || _inRow ? null : key;

  @override
  String toString() => key.isEmpty ? message : '$key: $message';

  /// `[goods, 2, qty]` → `goods[2].qty`.
  static String keyOf(List<Object> path) {
    final out = StringBuffer();
    for (final seg in path) {
      if (seg is int) {
        out.write('[$seg]');
      } else {
        if (out.isNotEmpty) out.write('.');
        out.write(seg);
      }
    }
    return out.toString();
  }
}

/// The order of a form's fields: it defines what «the first error» means and
/// which errors the form can show next to a field.
class FormOrder {
  const FormOrder({this.fields = const [], this.tables = const {}});

  /// The standard details, the header fields and the table parts of a document
  /// type, in metadata order; a block of analytics appears as the fields of its
  /// types ([AnalyticsBlocks.expand] over the [header] of the document,
  /// [AnalyticsBlocks.expandColumns]).
  factory FormOrder.ofDocument(
    DocumentTypeMeta meta, {
    AnalyticsBlocks blocks = AnalyticsBlocks.none,
    JsonMap header = const {},
    Map<String, AccountMeta> accounts = const {},
  }) => FormOrder(
    fields: [
      'number',
      'date',
      'org',
      for (final f in blocks.expand(
        meta.fields,
        values: header,
        accounts: accounts,
      ))
        f.name,
      'comment',
    ],
    tables: {
      for (final t in meta.tables)
        t.name: [
          for (final f in blocks.expandColumns(t.fields, accounts: accounts))
            f.name,
        ],
    },
  );

  /// The code, the name, the data fields and the table parts of a catalog
  /// type, in the order of the metadata.
  factory FormOrder.ofCatalog(CatalogTypeMeta meta) => FormOrder(
    fields: ['code', 'name', 'parent', for (final f in meta.fields) f.name],
    tables: {
      for (final t in meta.tables) t.name: [for (final f in t.fields) f.name],
    },
  );

  /// Header / card fields, first to last.
  final List<String> fields;

  /// Table parts, first to last, each with its columns in order.
  final Map<String, List<String>> tables;

  /// Whether the form has a place for [e].
  bool contains(ValidationError e) {
    if (e.isGeneral) return false;
    final table = e.table;
    if (table == null) return fields.contains(e.key);
    final columns = tables[table];
    if (columns == null) return false;
    final column = e.column;
    return column == null || columns.contains(column);
  }
}

/// The field messages of a failed call.
class ValidationErrors {
  const ValidationErrors(this.all);

  /// The messages of [error] (`error.data.messages` of an [RpcException]);
  /// [none] for anything else. [form] says what the paths address.
  factory ValidationErrors.of(
    Object? error, {
    ValidationForm form = ValidationForm.params,
  }) {
    if (error is! RpcException) return none;
    final data = error.data;
    if (data is! Map) return none;
    final raw = data['messages'];
    if (raw is! List || raw.isEmpty) return none;
    return ValidationErrors.parsed(raw, form: form);
  }

  /// The messages `[{field, message, code, …}]` of an answer: of an error, or
  /// the `damaged` fields of a document.
  factory ValidationErrors.parsed(
    List<Object?> raw, {
    ValidationForm form = ValidationForm.params,
  }) {
    if (raw.isEmpty) return none;
    return ValidationErrors([
      for (final m in raw)
        if (m is Map)
          _parse(m, form)
        else if (m != null)
          ValidationError(message: m.toString()),
    ]);
  }

  static const none = ValidationErrors([]);

  /// Locates in the form a path [field] written as a server message would carry
  /// it (`goods[2].qty`, `header.counterparty`, `data.edrpou`) or as a JSON
  /// Pointer (`/tables/goods/2/qty`). The result is a message without words, so
  /// that forms can lead to it the way they lead to an error
  /// (`ScreenContextReader.focusField`).
  static ValidationError placeOf(
    String field, {
    ValidationForm form = ValidationForm.params,
  }) => _parse(
    field.startsWith('/') ? {'pointer': field} : {'field': field},
    form,
  );

  /// Every message, in server order.
  final List<ValidationError> all;

  bool get isEmpty => all.isEmpty;
  bool get isNotEmpty => all.isNotEmpty;
  int get length => all.length;

  /// The texts of all messages, in server order.
  List<String> get messages => [for (final e in all) e.message];

  /// Errors of the header / card field [name] (`counterparty`, `date`).
  List<ValidationError> forField(String name) => [
    for (final e in all)
      if (e.headerField == name) e,
  ];

  /// The text under the field [name]: its messages, one per line; `null`
  /// without errors.
  String? fieldMessage(String name) => _lines(forField(name));

  /// Errors of one cell of a table part.
  List<ValidationError> forCell(String table, int row, String field) => [
    for (final e in all)
      if (e.table == table && e.row == row && e.column == field) e,
  ];

  /// The text of a cell: its messages, one per line; `null` if there are none.
  String? cellMessage(String table, int row, String field) =>
      _lines(forCell(table, row, field));

  /// Errors in the rows of [table] (cells and whole rows).
  List<ValidationError> forTable(String table) => [
    for (final e in all)
      if (e.table == table) e,
  ];

  /// Table parts with errors, in the order of the first error of each.
  Set<String> get tables => {for (final e in all) ?e.table};

  /// Messages not addressed to any field (the whole document, a closed
  /// period): the banner of the form shows them.
  List<ValidationError> get general => [
    for (final e in all)
      if (e.isGeneral) e,
  ];

  /// Messages the form [order] has no place for (the general ones and those of
  /// fields it does not show); the banner must show them, or they are lost.
  List<ValidationError> unmapped(FormOrder order) => [
    for (final e in all)
      if (!order.contains(e)) e,
  ];

  /// The first addressed error in the order of a form without metadata: header
  /// fields as the server ordered them, then table parts by the first error of
  /// each, row by row. `null` if no error has a place.
  ValidationError? get first => _first(null);

  /// The first error in the order of the form [order] (to focus it): header
  /// fields, then table parts row by row, column by column; an error the
  /// form has no place for comes after the ones it has.
  ValidationError? firstIn(FormOrder order) => _first(order);

  /// The messages by [ValidationError.key] (`counterparty`, `goods[2].qty`),
  /// without the general ones: what forms show next to a field. Of two messages
  /// for one field, the later one stays.
  Map<String, String> byKey() => {
    for (final e in all)
      if (!e.isGeneral) e.key: e.message,
  };

  /// All messages of each key; the general ones are under `''`.
  Map<String, List<String>> messagesByKey() {
    final out = <String, List<String>>{};
    for (final e in all) {
      (out[e.key] ??= []).add(e.message);
    }
    return out;
  }

  /// The addressed errors (without the general ones) in the order of the form
  /// [order]: header fields, then table parts row by row, column by column;
  /// errors the form has no place for come after those it has. This is the
  /// order of «Наступна помилка» (F8).
  List<ValidationError> inOrder(FormOrder order) => _sorted(order);

  /// The number of distinct messages: the «N помилок» counter of a form's
  /// banner. The same text twice at one place counts once.
  int get distinctCount => {for (final e in all) (e.key, e.message)}.length;

  ValidationError? _first(FormOrder? order) => _sorted(order).firstOrNull;

  List<ValidationError> _sorted(FormOrder? order) {
    final tableOrder = order?.tables.keys.toList() ?? tables.toList();
    (int, int, int, int) rank(ValidationError e) {
      const last = 1 << 30;
      int at(List<String>? names, String? name) {
        if (names == null || name == null) return 0;
        final i = names.indexOf(name);
        return i < 0 ? last : i;
      }

      final table = e.table;
      if (table == null) return (0, at(order?.fields, e.key), 0, 0);
      final t = tableOrder.indexOf(table);
      return (
        1,
        t < 0 ? last : t,
        e.row ?? 0,
        e.column == null ? -1 : at(order?.tables[table], e.column),
      );
    }

    final ranked = [
      for (final (i, e) in all.indexed)
        if (!e.isGeneral) (rank(e), i, e),
    ];
    // stable: errors of equal rank keep the server's order
    ranked.sort((a, b) {
      if (_less(a.$1, b.$1)) return -1;
      if (_less(b.$1, a.$1)) return 1;
      return a.$2.compareTo(b.$2);
    });
    return [for (final r in ranked) r.$3];
  }

  static bool _less((int, int, int, int) a, (int, int, int, int) b) {
    if (a.$1 != b.$1) return a.$1 < b.$1;
    if (a.$2 != b.$2) return a.$2 < b.$2;
    if (a.$3 != b.$3) return a.$3 < b.$3;
    return a.$4 < b.$4;
  }

  static String? _lines(List<ValidationError> errors) {
    if (errors.isEmpty) return null;
    final seen = <String>{};
    return [
      for (final e in errors)
        if (seen.add(e.message)) e.message,
    ].join('\n');
  }

  static ValidationError _parse(Map<Object?, Object?> m, ValidationForm form) {
    final field = m['field']?.toString();
    final pointer = m['pointer']?.toString();
    // The path the forms have always keyed by wins; the pointer places a
    // message that has no path.
    final segments = (field != null && field.isNotEmpty)
        ? _fieldSegments(field)
        : (pointer != null && pointer.isNotEmpty)
        ? _pointerSegments(pointer)
        : const <Object>[];
    return ValidationError(
      message: m['message']?.toString() ?? '',
      field: field,
      code: m['code']?.toString(),
      rule: m['rule']?.toString(),
      params: m['params'],
      pointer: pointer,
      path: _withoutEnvelope(segments, form),
    );
  }

  /// `data.children[0].name` → `[data, children, 0, name]`.
  static List<Object> _fieldSegments(String field) {
    final out = <Object>[];
    final cur = StringBuffer();
    var indexed = false;
    void flush() {
      if (cur.isEmpty) return;
      final text = cur.toString();
      cur.clear();
      out.add(indexed ? (int.tryParse(text) ?? text) : text);
    }

    for (final c in field.split('')) {
      switch (c) {
        case '.':
          flush();
          indexed = false;
        case '[':
          flush();
          indexed = true;
        case ']':
          flush();
          indexed = false;
        default:
          cur.write(c);
      }
    }
    flush();
    return out;
  }

  /// `/tables/goods/2/qty` → `[tables, goods, 2, qty]` (RFC 6901: `~1` is
  /// `/`, `~0` is `~`); a segment of digits is a row index.
  static List<Object> _pointerSegments(String pointer) => [
    for (final raw in pointer.split('/').skip(1))
      int.tryParse(raw) ?? raw.replaceAll('~1', '/').replaceAll('~0', '~'),
  ];

  static List<Object> _withoutEnvelope(
    List<Object> segments,
    ValidationForm form,
  ) {
    if (segments.length < 2) return segments;
    final envelope = switch (form) {
      ValidationForm.document => const {'header', 'tables'},
      ValidationForm.catalogItem => const {'data'},
      ValidationForm.params => const <String>{},
    };
    return envelope.contains(segments.first) ? segments.sublist(1) : segments;
  }
}
