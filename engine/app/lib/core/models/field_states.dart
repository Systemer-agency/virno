import '../json.dart';
import 'condition.dart';
import 'meta.dart';
import 'server_enums.g.dart';

// The cause of a read-only form is a generated enum.
export 'server_enums.g.dart' show ReadOnlyCause;

/// The state the server decided for one field of an instance
/// (`fieldStates.<path>`). Only the attributes that differ from the metadata
/// are set: `null` means «as the metadata says» (visible; `required` and
/// `readOnly` of `FieldMeta`; every value of `enumValues`).
class FieldState {
  const FieldState({
    this.visible,
    this.required,
    this.readOnly,
    this.hint,
    this.options,
    this.disabledOptions,
    this.explained,
    this.cause,
    this.label,
    this.help,
  });

  factory FieldState.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final hint = r.optString('hint');
    return FieldState(
      visible: _optBool(json['visible']),
      required: _optBool(json['required']),
      readOnly: _optBool(json['readOnly']),
      hint: (hint == null || hint.isEmpty) ? null : hint,
      options: r.has('options') ? r.stringList('options') : null,
      disabledOptions: json['disabledOptions'] is Map
          ? {
              for (final e in asJsonMap(
                json['disabledOptions'],
                'disabledOptions',
              ).entries)
                e.key: '${e.value}',
            }
          : null,
      explained: _optBool(json['explained']),
      cause: ReadOnlyCause.parse(json['cause']),
      label: r.optString('label'),
      help: r.optString('help'),
    );
  }

  /// No state of its own: everything as in the metadata.
  static const none = FieldState();

  static bool? _optBool(Object? v) => v is bool ? v : null;

  final bool? visible;
  final bool? required;
  final bool? readOnly;

  /// Why the field has this state, for the user (shown under the field).
  final String? hint;

  /// The values offered for an `enum` field of this instance, in the order of
  /// the metadata; `null` means every value.
  final List<String>? options;

  /// The values of an `enum` field that are shown but not offered to the
  /// caller, each with the reason (a value that needs a permission the caller
  /// lacks): the option is disabled and says why.
  final Map<String, String>? disabledOptions;

  /// Whether the value has a stored explanation of its calculation (the «?»
  /// mark; for a column, at the path `<table>/*/<field>`).
  final bool? explained;

  /// Why the whole form is read-only (`fieldStates[""].cause`): the form shows
  /// the missing-right strip or the closed-period strip. `null` if the server
  /// did not say (an older one); the form then shows the closed-period strip.
  final ReadOnlyCause? cause;

  /// The field label for the instance's organization (from its wording,
  /// `FieldMeta.wordings`), shown instead of the metadata label; for a column,
  /// at the path `<table>/*/<field>`.
  final String? label;

  /// The hint of the field (the metadata one, not [hint] under the field) for
  /// the instance's organization, from the same wording; an empty text means no
  /// hint.
  final String? help;

  /// The server hides the field (`visible: false`).
  bool get isHidden => visible == false;

  /// The server requires the field (`required: true`).
  bool get isRequired => required == true;

  /// The server locks the field (`readOnly: true`).
  bool get isReadOnly => readOnly == true;

  /// The value can be explained (`explained: true`).
  bool get isExplained => explained == true;

  bool get isEmpty =>
      visible == null &&
      required == null &&
      readOnly == null &&
      hint == null &&
      options == null &&
      disabledOptions == null &&
      explained == null &&
      cause == null &&
      label == null &&
      help == null;

  JsonMap toJson() => {
    'visible': ?visible,
    'required': ?required,
    'readOnly': ?readOnly,
    'options': ?options,
    'disabledOptions': ?disabledOptions,
    'hint': ?hint,
    'explained': ?explained,
    'cause': ?cause?.wire,
    'label': ?label,
    'help': ?help,
  };

  @override
  String toString() => 'FieldState(${toJson()})';
}

/// What a form currently does with one field of an instance, combining the
/// metadata, the server's state of the instance and the conditions of the field
/// ([FieldStates.viewOf], [FieldStates.viewOfCell]).
class FieldView {
  const FieldView({
    required this.meta,
    this.visible = true,
    this.hint,
    this.options,
    this.disabledOptions,
  });

  /// The field with `required` and `readOnly` as they are for the instance.
  final FieldMeta meta;

  /// Whether the form shows the field (a hidden cell of a table part is blank
  /// and cannot be edited).
  final bool visible;

  /// The reason for the state, shown under the field.
  final String? hint;

  /// The values offered for an `enum` field of the instance; `null` means every
  /// value in the metadata.
  final List<String>? options;

  /// The values of an `enum` field shown disabled, with the reason
  /// ([FieldState.disabledOptions]).
  final Map<String, String>? disabledOptions;

  bool get required => meta.required;
  bool get readOnly => meta.readOnly;
}

/// The `fieldStates` of a document or a catalog item (`doc.get`,
/// `doc.recalculate`, `catalog.get`, `catalog.save`, `catalog.new`): the
/// server's final say on which fields of this instance are visible, required
/// and locked.
///
/// Paths are relative to the form and work the same for documents and catalogs:
/// * `counterparty`: a header or card field, also the standard `number`,
///   `date`, `org`, `comment` of a document ([stateOf]);
/// * `goods`: a whole table part, whose rows cannot be added, changed or
///   removed ([stateOfTable]);
/// * `goods/2/qty`: a field in row 2 (zero-based) of a table part
///   ([stateOfCell]).
///
/// The states describe the values the server saw. Once the user edits the form,
/// they are [stale] until the next answer: the attributes decided by a field
/// condition (`visibleWhen`, `requiredWhen`) then follow the condition, so the
/// form reacts immediately; everything else (a closed period, a module's state,
/// `readOnlyWhen` on the saved version, options, hints) stays as the server
/// last said. [viewOf] and [viewOfCell] apply this rule; forms and builders
/// read them.
class FieldStates {
  const FieldStates(
    Map<String, FieldState> byPath, {
    this.known = true,
    this.stale = false,
  }) : _byPath = byPath;

  /// Parses `fieldStates`; an absent key gives [unknown].
  factory FieldStates.fromJson(Object? json) {
    if (json == null) return unknown;
    final map = asJsonMap(json, 'fieldStates');
    return FieldStates({
      for (final e in map.entries)
        if (e.value is Map)
          e.key: FieldState.fromJson(asJsonMap(e.value, e.key)),
    });
  }

  /// The answer carried no `fieldStates` (`doc.new`, `doc.save`, an older
  /// server): the form follows the metadata and its conditions alone.
  static const unknown = FieldStates({}, known: false);

  /// The server sent no states: every field as in the metadata.
  static const empty = FieldStates({});

  final Map<String, FieldState> _byPath;

  /// Whether the server sent `fieldStates` at all (an empty object is a
  /// known state: nothing differs from the metadata).
  final bool known;

  /// The form values changed since the server computed the states.
  final bool stale;

  bool get isEmpty => _byPath.isEmpty;

  /// All paths that have a state, in form order.
  Iterable<String> get paths => _byPath.keys;

  /// The state at the raw [path] (`counterparty`, `goods`, `goods/2/qty`).
  FieldState operator [](String path) => _byPath[path] ?? FieldState.none;

  /// Path of a cell: `goods/2/qty`.
  static String cellPath(String table, int row, String field) =>
      '$table/$row/$field';

  /// State of a header / card field (or of a standard requisite of a
  /// document: `number`, `date`, `org`, `comment`).
  FieldState stateOf(String field) => this[field];

  /// State of a whole table part.
  FieldState stateOfTable(String table) => this[table];

  /// The cell's own state, without the state of the table (see
  /// [isCellReadOnly]).
  FieldState stateOfCell(String table, int row, String field) =>
      _byPath.isEmpty ? FieldState.none : this[cellPath(table, row, field)];

  /// The table part cannot be changed at all.
  bool isTableReadOnly(String table) => stateOfTable(table).isReadOnly;

  /// Whether the form shows the table part [table]; it does not if the server
  /// says the table is not for the instance's organization
  /// (`fieldStates.<table>.visible: false`, `TableMeta.applies`).
  bool isTableShown(String table) => !stateOfTable(table).isHidden;

  /// The state of the column [field] of [table] (`<table>/*/<field>`): its
  /// label and hint for the instance's organization, and its explanation mark.
  FieldState stateOfColumn(String table, String field) =>
      _byPath.isEmpty ? FieldState.none : this['$table/*/$field'];

  /// [f] with the label and hint the server chose for the instance's
  /// organization ([FieldState.label], [FieldState.help]); the field unchanged
  /// if the state gives none.
  static FieldMeta worded(FieldMeta f, FieldState s) =>
      s.label == null && s.help == null
      ? f
      : f.copyWith(label: s.label, hint: s.help);

  /// The table parts in [tables] that the form shows ([isTableShown]), each
  /// with its columns worded for the instance's organization ([stateOfColumn]);
  /// a table without special wording is returned as the same object.
  List<TableMeta> shownTables(List<TableMeta> tables) => [
    for (final t in tables)
      if (isTableShown(t.name)) wordedTable(t),
  ];

  /// [t] with the label and the hint of each column the server worded for
  /// the organization of the instance; itself when none.
  TableMeta wordedTable(TableMeta t) {
    if (_byPath.isEmpty) return t;
    final fields = [
      for (final f in t.fields) worded(f, stateOfColumn(t.name, f.name)),
    ];
    if (fields.indexed.every((e) => identical(e.$2, t.fields[e.$1]))) return t;
    return TableMeta(
      name: t.name,
      label: t.label,
      fields: fields,
      shape: t.shape,
      applies: t.applies,
    );
  }

  /// Whether the header field [field] has an explanation of its calculation
  /// (`explained`). This holds only while the states describe the saved
  /// version: after an edit ([stale]) the marks are gone until the next save.
  bool isExplained(String field) => !stale && stateOf(field).isExplained;

  /// Whether the cell [field] in row [row] of [table] has an explanation, by
  /// its own state or else the state of the column (`<table>/*/<field>`). Like
  /// [isExplained], never while [stale].
  bool isCellExplained(String table, int row, String field) {
    if (stale || _byPath.isEmpty) return false;
    return this[cellPath(table, row, field)].explained ??
        this['$table/*/$field'].isExplained;
  }

  /// Whether the document total [key] (`total`, `toPay`) has an explanation,
  /// according to the state at its subject address `total:<key>` (field paths
  /// have no `:`, so it never names a field). Like [isExplained], never while
  /// [stale].
  bool isTotalExplained(String key) => isExplained(totalPath(key));

  /// The state path of the total [key]: its subject address, `total:<key>`.
  static String totalPath(String key) => 'total:$key';

  /// Whether any value of the saved version has an explanation, so the marks
  /// are shown or, after an edit, were shown.
  bool get hasExplained => _byPath.values.any((s) => s.isExplained);

  /// The cell cannot be edited: its table or the cell itself is read-only.
  bool isCellReadOnly(String table, int row, String field) =>
      isTableReadOnly(table) || stateOfCell(table, row, field).isReadOnly;

  /// These states with the warnings [notes] added under their fields, after
  /// each field's own [FieldState.hint]. [notes] maps a path to a text, such as
  /// the check digit of a code the server warned about on `catalog.save`. This
  /// is the line under the field that is not an error (as the wizard shows the
  /// check digit).
  FieldStates withNotes(Map<String, String> notes) {
    if (notes.isEmpty) return this;
    final out = Map<String, FieldState>.of(_byPath);
    for (final MapEntry(key: path, value: note) in notes.entries) {
      final s = out[path] ?? FieldState.none;
      out[path] = FieldState(
        visible: s.visible,
        required: s.required,
        readOnly: s.readOnly,
        hint: s.hint == null ? note : '${s.hint}\n$note',
        options: s.options,
        disabledOptions: s.disabledOptions,
        explained: s.explained,
        cause: s.cause,
        label: s.label,
        help: s.help,
      );
    }
    return FieldStates(out, known: known, stale: stale);
  }

  /// These states overlaid with [over], path by path: the states a
  /// `choice.links.calculate` answer gives for the fields its links decide, for
  /// the values after the change (an employee's name is read-only while an
  /// individual is chosen). The other paths are unchanged.
  FieldStates withStates(FieldStates over) {
    if (over.isEmpty) return this;
    return FieldStates(
      {..._byPath, ...over._byPath},
      known: known,
      stale: stale,
    );
  }

  /// These states marked [stale], after the user has edited the form.
  FieldStates get outdated =>
      stale ? this : FieldStates(_byPath, known: known, stale: true);

  /// These states without the cell states of [table]: its rows were inserted,
  /// removed or moved, so the row numbers in the server's answer no longer
  /// point to the same rows. The states of the table itself and of its columns
  /// (`<table>/*/<field>`) stay.
  FieldStates withoutRowsOf(String table) {
    final prefix = '$table/';
    bool ofRow(String p) => p.startsWith(prefix) && !p.startsWith('$table/*/');
    if (!_byPath.keys.any(ofRow)) return outdated;
    return FieldStates(
      {
        for (final e in _byPath.entries)
          if (!ofRow(e.key)) e.key: e.value,
      },
      known: known,
      stale: true,
    );
  }

  // The server's answer is missing or older than the form values: the
  // conditions of a field decide what they can.
  bool get _conditionsDecide => stale || !known;

  /// What the form does with the header / card field [f] for its current
  /// [values] (the header of a document, the data of a catalog item).
  FieldView viewOf(FieldMeta f, JsonMap values) => _view(
    f,
    stateOf(f.name),
    clientVisible: f.isVisibleIn(values),
    clientRequired: () => f.isRequiredIn(values),
  );

  /// What the form does with the field [f] in row [row] of [table]: [rowValues]
  /// are the values of the row, [values] those of the header / card. A
  /// condition reads a field of the row if the table has it, otherwise of the
  /// header (the server's scope rule). The lock of the whole table is not part
  /// of the cell: see [isTableReadOnly].
  FieldView viewOfCell(
    TableMeta table,
    int row,
    FieldMeta f,
    JsonMap values,
    JsonMap rowValues,
  ) {
    bool inRow(String name) => table.fields.any((x) => x.name == name);
    final w = f.visibleWhen;
    return _view(
      f,
      stateOfCell(table.name, row, f.name),
      clientVisible:
          !f.hidden && (w == null || _holds(w, values, rowValues, inRow)),
      clientRequired: () =>
          f.required || _holds(f.requiredWhen, values, rowValues, inRow),
    );
  }

  /// Whether the column [f] of [table] is marked as required: by the metadata,
  /// by the server in some row, or, while the server's answer is missing or
  /// outdated, by a `requiredWhen` that reads only the header [values].
  bool isColumnRequired(TableMeta table, FieldMeta f, JsonMap values) {
    if (f.required) return true;
    final c = f.requiredWhen;
    if (c != null &&
        _conditionsDecide &&
        !c.fields.any((name) => table.fields.any((x) => x.name == name))) {
      return c.holdsIn(values);
    }
    if (_byPath.isEmpty) return false;
    final prefix = '${table.name}/';
    final suffix = '/${f.name}';
    for (final e in _byPath.entries) {
      final p = e.key;
      if (e.value.isRequired &&
          p.length > prefix.length + suffix.length &&
          p.startsWith(prefix) &&
          p.endsWith(suffix) &&
          int.tryParse(p.substring(prefix.length, p.length - suffix.length)) !=
              null) {
        return true;
      }
    }
    return false;
  }

  static bool _holds(
    Condition? c,
    JsonMap values,
    JsonMap rowValues,
    bool Function(String name) inRow,
  ) =>
      c != null &&
      c.holds((name) => inRow(name) ? rowValues[name] : values[name]);

  FieldView _view(
    FieldMeta f,
    FieldState s, {
    required bool clientVisible,
    required bool Function() clientRequired,
  }) {
    final visible =
        !f.hidden &&
        (_conditionsDecide && f.visibleWhen != null
            ? clientVisible
            : s.visible ?? clientVisible);
    final required = _conditionsDecide && f.requiredWhen != null
        ? clientRequired()
        : s.required ?? f.required;
    final readOnly = s.readOnly ?? f.readOnly;
    final w = worded(f, s);
    return FieldView(
      meta: required == w.required && readOnly == w.readOnly
          ? w
          : w.copyWith(required: required, readOnly: readOnly),
      visible: visible,
      hint: s.hint,
      options: s.options,
      disabledOptions: s.disabledOptions,
    );
  }

  JsonMap toJson() => {
    for (final e in _byPath.entries) e.key: e.value.toJson(),
  };

  @override
  String toString() => known ? 'FieldStates(${toJson()})' : 'FieldStates(?)';
}
