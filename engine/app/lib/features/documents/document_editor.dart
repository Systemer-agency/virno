import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../../core/call_gate.dart';
import '../../core/api/ledger_api.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/rpc/rpc_exception.dart';
import '../../core/validation/form_validation.dart';
import '../../core/validation/validation_errors.dart';
import 'table_grid_source.dart';

/// Editing state of one document form.
///
/// * every edit produces a new immutable [Document];
/// * committed edits trigger `doc.recalculate` — the server computes line sums,
///   VAT and totals; responses that arrive after newer local edits are
///   discarded (and a fresh recalc is issued);
/// * the paths the user changed travel with the recalc (`changed`), so that the
///   server clears and fills the dependent fields (choice parameters) and
///   reports it in `choiceNotices`; the paths are dropped only when an answer
///   that saw them is applied;
/// * actions (save/post/unpost/mark/copy) replace the document with the
///   server's answer and keep the last error for display.
class DocumentEditor extends ChangeNotifier implements TableGridSource {
  DocumentEditor({required this.api, required this.meta});

  final LedgerApi api;
  final DocumentTypeMeta meta;

  Document? _doc;
  Object? _loadError;
  Object? _actionError;
  bool _dirty = false;

  /// One call of the server at a time: a save, a posting, a command, a
  /// reread.
  late final CallGate _call = CallGate(onChange: _notify);
  int _recalcInFlight = 0;
  int _editSeq = 0;
  bool _disposed = false;

  /// Paths changed by the user since the last applied recalc answer
  /// (`counterparty`, `goods[2].item`), in the order of the edits.
  final _changed = <String>{};

  /// Called with the `choiceNotices` of an applied recalc answer and of a
  /// saved document (the fields the save filled itself): the form shows them
  /// unobtrusively (a snack bar).
  void Function(List<ServerNotice> notices)? onChoiceNotices;

  /// Called with the document that the server saved for [save] or [post] (the
  /// form tells whoever put its initial body, `PreparedFormSession`).
  void Function(Document saved)? onSaved;

  /// Called when the form rejects [save] or [post] by the rules of the type and
  /// sends nothing. It gets the method it would have called and the error (the
  /// form puts it into the diagnostics, `ScreenContext.lastError`).
  void Function(String method, RpcException refusal)? onLocalRefusal;

  /// Paths changed since the last applied recalc (for tests and debugging).
  List<String> get changedPaths => List.unmodifiable(_changed);

  /// Bumps after every server round trip that may change movements,
  /// related documents or versions (panels reload on change).
  int revision = 0;

  /// Bumps when the form gets a whole new document (opened, re-read with
  /// F5 / «Оновити»): the field editors start afresh instead of keeping the
  /// text typed into the replaced version.
  int generation = 0;

  Document? get doc => _doc;

  /// The table parts the form shows, in metadata order: those that apply to the
  /// organization of the document (`fieldStates.<table>.visible`,
  /// `TableMeta.applies`), with columns labelled for it
  /// (`fieldStates["<table>/*/<field>"]`). Returns the same list while the
  /// states are the same, so the grids keep their state.
  List<TableMeta> get tables {
    final states = _doc?.fieldStates ?? FieldStates.unknown;
    if (!identical(states, _tablesOf)) {
      _tablesOf = states;
      // A table whose wording is unchanged stays the same object.
      final shown = [
        for (final t in states.shownTables(meta.tables))
          _tables.where((c) => _sameWording(c, t)).firstOrNull ?? t,
      ];
      final same =
          shown.length == _tables.length &&
          shown.indexed.every((e) => identical(e.$2, _tables[e.$1]));
      if (!same) _tables = shown;
    }
    return _tables;
  }

  static bool _sameWording(TableMeta a, TableMeta b) =>
      a.name == b.name &&
      a.fields.length == b.fields.length &&
      a.fields.indexed.every(
        (e) =>
            e.$2.label == b.fields[e.$1].label &&
            e.$2.hint == b.fields[e.$1].hint,
      );

  FieldStates? _tablesOf;
  late List<TableMeta> _tables = meta.tables;

  @override
  JsonMap get formValues => _doc?.header ?? const <String, Object?>{};

  @override
  List<DocRow> rows(String table) => _doc?.rows(table) ?? const [];

  @override
  ChoiceRequest choiceFor(String table, int row, String field) {
    final doc = _doc!;
    final rows = doc.rows(table);
    return (
      form: ChoiceForm.document(doc.type),
      field: field,
      table: table,
      org: doc.org,
      date: doc.date,
      values: doc.header,
      row: row >= 0 && row < rows.length ? rows[row] : null,
    );
  }

  Object? get loadError => _loadError;
  Object? get actionError => _actionError;

  /// The call that produced [actionError]: its method (`doc.save`,
  /// `doc.recalculate`, a command of a module) and whether that save was a
  /// posting (`doc.save` with `post: true`). For an error that the form found
  /// by the rules of the type, it is the call the form did not send. `null` if
  /// there is no error.
  ({String method, bool posting})? get actionCall =>
      _actionError == null ? null : _actionCall;
  ({String method, bool posting}) _actionCall = (
    method: 'doc.save',
    posting: false,
  );

  /// The last action failed with [e] in the call [method].
  void _failed(Object e, String method, {bool posting = false}) {
    _actionError = e;
    _actionCall = (method: method, posting: posting);
    if (method != 'doc.recalculate') _refusedAt = _editSeq;
  }

  /// The edit ([editSeq]) at which a save, a posting, the rules of the form or
  /// a command were rejected (`-1` if none). A recalc response removes the
  /// rejection only if it answers a later edit. When Ctrl+Enter follows typing
  /// immediately, the save is sent while the recalc of the typed value is still
  /// in flight, and the field that lost focus to the error commits its text
  /// once more. Neither response is to a new value, and the field must not stay
  /// red without its error text.
  int _refusedAt = -1;

  /// The roles changed and the server now rejects this document for the user
  /// (1007 `FORBIDDEN` from [recheckAccess]); `null` if access is unchanged.
  /// The form keeps what was typed and says that a save is rejected.
  RpcException? get accessLost => _accessLost;
  RpcException? _accessLost;
  bool get dirty => _dirty;
  bool get busy => _call.running;

  /// Whether the saved version the form started from has explanations of its
  /// calculated numbers (`fieldStates.explained`). After an edit their marks
  /// disappear, and the form says they come back with the next save.
  bool get explainedOnSave => _explainedOnSave;
  bool _explainedOnSave = false;
  bool get recalculating => _recalcInFlight > 0;

  /// Completes once no `doc.recalculate` is in flight; the document then holds
  /// the server's response to its last edit (`availableActions`, the states of
  /// the fields). `null` when none is in flight.
  Future<void>? get recalculation =>
      recalculating ? (_recalculated ??= Completer<void>()).future : null;
  Completer<void>? _recalculated;
  bool get isLoaded => _doc != null;

  /// Field-level validation messages of the last failed action, keyed by
  /// path (`counterparty`, `goods[2].qty`).
  @override
  Map<String, String> get fieldErrors => validationErrors.byKey();

  /// The messages of the last failed action by their place in the document
  /// (header field, table part cell, the document as a whole).
  ///
  /// Damaged stored values of the loaded document (`damaged`) also count as
  /// errors of their fields, until the accountant saves it with those fields
  /// fixed. The error of an action on the same field takes priority.
  ValidationErrors get validationErrors {
    final action = ValidationErrors.of(
      _actionError,
      form: ValidationForm.document,
    );
    final damaged = _doc?.damaged ?? const <ServerNotice>[];
    if (damaged.isEmpty) return action;
    final stored = ValidationErrors.parsed([
      for (final d in damaged)
        {'field': d.field, 'message': d.message, 'code': 'DAMAGED'},
    ], form: ValidationForm.document);
    final fields = {for (final m in action.all) m.field};
    return ValidationErrors([
      ...action.all,
      for (final m in stored.all)
        if (!fields.contains(m.field)) m,
    ]);
  }

  /// The field states that the server decides for the document (`fieldStates`);
  /// the header and the grid of a table part consult them.
  @override
  FieldStates get fieldStates => _doc?.fieldStates ?? FieldStates.unknown;

  void _notify() {
    // Records the marks of a version the form shows unchanged; after an edit it
    // keeps what the saved version had.
    final d = _doc;
    if (d != null && !_dirty) _explainedOnSave = d.fieldStates.hasExplained;
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  // --- loading -------------------------------------------------------------

  Future<void> loadExisting(String id) => _load(() => api.docGet(id));

  /// Opens a new draft. [date] (`YYYY-MM-DD`) dates it; without it the server
  /// picks today or the first open day. A new draft nobody has typed into does
  /// not count as changed, so closing it asks nothing. A draft entered «на
  /// підставі» holds what the user asked for (the server filled it from the
  /// source), so it starts as changed.
  ///
  /// Then the commands of the type marked [DocumentCommandMeta.onNew] run on
  /// it, each in its own request while the form is busy (the rows of «Заява зі
  /// скаргою (Д6)» come from the history of the books, a computation `doc.new`
  /// does not do). Only available commands run, and what they fill does not
  /// make the draft changed: it is what the program proposes, as with what
  /// `doc.new` fills.
  Future<void> loadNew({
    required String org,
    String? basedOn,
    String? date,
  }) async {
    await _load(
      () => api.docNew(meta.code, org, basedOn: basedOn, date: date),
      dirty: basedOn != null,
    );
    for (final c in meta.commands.where((c) => c.onNew)) {
      final d = _doc;
      if (d == null || !d.isNew) return;
      if (!d.availableActions.isEnabled(c.method, orElse: false)) continue;
      final dirty = _dirty;
      if (await runCommand(c.method) != null) {
        _dirty = dirty;
        _notify();
      }
    }
  }

  /// Marks the values at [paths] (`counterparty`, `goods[0].item`) as put into
  /// the form all at once, as if typed. The next [recalc] tells the server, so
  /// that it fills and clears the fields that depend on them (used for the
  /// initial body of a new form).
  void markChanged(Iterable<String> paths) => _changed.addAll(paths);

  /// Shows the same draft with the names of its references that the server gave
  /// (`catalog.get`) and the references it does not show emptied, before the
  /// form shows it. What is changed and the last error stay.
  void showNamed(Document doc) {
    _doc = doc;
    _notify();
  }

  /// Opens a document obtained elsewhere: a freshly loaded one, or an
  /// unsaved draft (a copy, a draft entered «на підставі»), which starts
  /// dirty.
  void open(Document document) {
    generation++;
    _changed.clear();
    _forgetAssisted();
    _doc = document;
    _dirty = document.isNew;
    _loadError = null;
    _staleOnServer = false;
    revision++;
    _notify();
  }

  // --- changes made elsewhere ------------------------------------------------

  bool _staleOnServer = false;
  ChangeAuthor? _staleBy;
  DateTime? _staleAt;

  /// Who changed the document on the server while the form had changes
  /// (`changes.since … by`); `null` if unknown.
  ChangeAuthor? get staleBy => _staleOnServer ? _staleBy : null;

  /// When the change arrived.
  DateTime? get staleAt => _staleOnServer ? _staleAt : null;

  /// Whether the server holds a newer version than the one in the form: it was
  /// changed in another window (or by the server, e.g. reposted during a month
  /// closing) while the form had unsaved changes, or saving hit a version
  /// conflict (1005). The form offers to reload it.
  bool get staleOnServer {
    final e = _actionError;
    return _staleOnServer || (e is RpcException && e.isConflict);
  }

  /// Reacts to a change of this document in the feed (`changes.since`):
  /// when the server has a newer version, a form without unsaved changes
  /// is reloaded silently and a form with changes is flagged
  /// [staleOnServer]. The changes caused by this form's own actions carry
  /// the version it already has and are ignored.
  Future<void> serverChanged({ChangeAuthor? by}) async {
    final d = _doc;
    if (d == null || d.isNew || busy) return;
    final Document fresh;
    try {
      fresh = await api.docGet(d.id!);
    } on Object {
      return; // e.g. deleted: the next action reports it
    }
    final current = _doc;
    if (_disposed || busy || current == null || current.id != fresh.id) {
      return;
    }
    if (fresh.version <= current.version) return;
    if (_dirty) {
      _staleOnServer = true;
      _staleBy = by;
      _staleAt = DateTime.now();
      _notify();
    } else {
      _editSeq++;
      open(fresh);
    }
  }

  /// «Оновити»: replaces the form with the server's version, dropping the
  /// unsaved changes.
  Future<void> reload() async {
    final d = _doc;
    if (d == null || d.isNew || busy) return;
    _actionError = null;
    await _call.run(() async {
      try {
        final fresh = await api.docGet(d.id!);
        _editSeq++;
        generation++;
        _changed.clear();
        _forgetAssisted();
        _doc = fresh;
        _dirty = false;
        _staleOnServer = false;
        revision++;
      } on Object catch (e) {
        _failed(e, 'doc.get');
      }
    });
  }

  /// Refreshes the state of the document, which may change on the server
  /// without a new version (a period closed or opened, a change of `period` in
  /// the feed). A form without changes re-reads the document; a form with
  /// changes asks `doc.recalculate` for the states of what it shows.
  Future<void> refreshStates() async {
    final d = _doc;
    if (d == null || d.isNew || busy) return;
    if (_dirty) return recalc();
    final Document fresh;
    try {
      fresh = await api.docGet(d.id!);
    } on Object {
      return;
    }
    if (_disposed || busy || _dirty || _doc?.id != fresh.id) return;
    _editSeq++;
    _doc = fresh;
    _notify();
  }

  /// Rechecks access after the roles of the users change (a row `access` of
  /// `changes.since`): the server says again what the user may do with this
  /// document. A form without changes re-reads it (its commands, the states of
  /// its fields, `refAccess`); a form with changes, or a new one, asks
  /// `doc.recalculate`, keeping what was typed. A 1007 `FORBIDDEN` rejection
  /// sets [accessLost]: the user may no longer view or change the document.
  Future<void> recheckAccess() async {
    final d = _doc;
    if (d == null || busy) return;
    try {
      if (_dirty || d.isNew) {
        final seq = _editSeq;
        final result = await api.docRecalc(d, changed: const []);
        if (_disposed || busy || seq != _editSeq) return;
        _doc = result;
      } else {
        final fresh = await api.docGet(d.id!);
        if (_disposed || busy || _dirty || _doc?.id != fresh.id) return;
        _editSeq++;
        _doc = fresh;
      }
      _accessLost = null;
    } on RpcException catch (e) {
      if (_disposed) return;
      _accessLost = e.isForbidden ? e : _accessLost;
    } on Object {
      return;
    }
    _notify();
  }

  Future<void> _load(
    Future<Document> Function() fetch, {
    bool dirty = false,
  }) async {
    _loadError = null;
    _notify();
    try {
      final d = await fetch();
      generation++;
      _changed.clear();
      _forgetAssisted();
      _doc = d;
      _dirty = dirty;
      revision++;
    } on Object catch (e) {
      _loadError = e;
    }
    _notify();
  }

  // --- edits ----------------------------------------------------------------

  void _apply(Document next, {required bool commit}) {
    _doc = next;
    _dirty = true;
    _editSeq++;
    _notify();
    if (commit) unawaited(recalc());
  }

  void setDate(String? iso, {required bool commit}) {
    final d = _doc;
    if (d == null || iso == null) return;
    // The date is a source of choice links (`date`, also for the context
    // `period`): `customer_return.sale` must be dated before it,
    // `gph_act.contract` must be active on it, and the employee employed on it.
    // Without it in `changed` the server never rechecks those fields, and a
    // stale value stays until posting fails.
    if (iso != d.date) _changed.add('date');
    _apply(d.copyWith(date: iso), commit: commit);
  }

  /// «Номер»: if empty, the server numbers the document when it is saved.
  void setNumber(String? number) {
    final d = _doc;
    if (d == null) return;
    final text = number?.trim() ?? '';
    final value = text.isEmpty ? null : text;
    if (value == d.number) return;
    // The number is not a source of conditions, so the states of the fields
    // stay.
    _apply(d.copyWith(number: value ?? ''), commit: false);
  }

  void setComment(String text) {
    final d = _doc;
    if (d == null) return;
    _apply(d.copyWith(comment: text), commit: false);
  }

  /// Whether a value set on a saved, unchanged document is the value it already
  /// has. Then there is no edit, at most a new presentation of it (an item
  /// renamed in its card by Ctrl+Shift+F4), and the document stays saved: no «
  /// *», no «Зберегти зміни?», no recalculation. The name of a reference is not
  /// part of the document.
  bool _keeps(Object? current, Object? value) =>
      !_dirty && jsonEncode(current) == jsonEncode(value);

  /// Shows [next], the same values in a new presentation, as is.
  void _present(Document next) {
    _doc = next;
    _notify();
  }

  /// Names of the values the form chose in the «Аналітика» blocks (id → name),
  /// used until the server responds with the name of every value by its path
  /// (`expense.analytics.expense_item$`).
  final blockNames = <String, String>{};

  /// Edits the field [name] of a block of analytics
  /// (`analytics.projects.project`, `costAddress.account`) in the header
  /// ([table] `null`) or in the row [row] of [table]. The block takes the value
  /// of the type ([AnalyticsBlocks.assign]), and the name of the value stays
  /// with the field. `changed` names the type, not the block
  /// (`entries[0].drAnalytics.user.t1`), so the server can tell a removed cost
  /// object from a typed value. Returns `false` if [name] is not a field of a
  /// block.
  bool setBlockField(
    String? table,
    int row,
    String name,
    Object? value, {
    String? repr,
    required bool commit,
    Map<String, AccountMeta> accounts = const {},
  }) {
    final d = _doc;
    if (d == null) return false;
    final fields = table == null ? meta.fields : meta.table(table)?.fields;
    if (fields == null || !AnalyticsBlocks.anyIn(fields)) return false;
    final rows = table == null ? null : d.rows(table);
    if (rows != null && (row < 0 || row >= rows.length)) return false;
    final values = rows == null ? d.header : rows[row];
    final edit = AnalyticsBlocks.assign(
      values,
      fields,
      name,
      value,
      accounts: accounts,
    );
    if (edit == null) return false;
    if (value is String && value.isNotEmpty) {
      if (repr != null) blockNames[value] = repr;
      // Sets the value's text both under the name of its field and under its
      // path in the block (the server put the old value's text there), so
      // another value's text never stays next to the new one.
      for (final at in {name, edit.path}) {
        final now = _doc!;
        _present(
          table == null
              ? now.withHeaderRepr(at, repr ?? blockNames[value])
              : now.withCellRepr(table, row, at, repr ?? blockNames[value]),
        );
      }
    }
    if (table == null) {
      _setHeader(edit.field, edit.value, commit: commit, path: edit.path);
    } else {
      _setCell(
        table,
        row,
        edit.field,
        edit.value,
        commit: commit,
        path: '$table[$row].${edit.path}',
      );
    }
    return true;
  }

  void setHeader(
    String field,
    Object? value, {
    String? repr,
    required bool commit,
  }) => _setHeader(field, value, repr: repr, commit: commit);

  /// Implements [setHeader]. [path] is what `changed` names: the field by
  /// default, or a type of a block ([setBlockField]).
  void _setHeader(
    String field,
    Object? value, {
    String? repr,
    required bool commit,
    String? path,
  }) {
    final d = _doc;
    if (d == null) return;
    if (_keeps(d.header[field], value)) {
      if (repr != null && repr != d.header['$field\$']) {
        _present(d.withHeaderRepr(field, repr));
      }
      return;
    }
    _changed.add(path ?? field);
    // A field that commits the text it already gave (it lost the focus) makes
    // no new edit, only the recalculation it asks for.
    if (commit &&
        jsonEncode(d.header[field]) == jsonEncode(value) &&
        (repr == null || repr == d.header['$field\$'])) {
      unawaited(recalc());
      return;
    }
    _apply(d.withHeaderValue(field, value, repr: repr), commit: commit);
  }

  @override
  void setCell(
    String table,
    int row,
    String field,
    Object? value, {
    String? repr,
    bool commit = true,
  }) => _setCell(table, row, field, value, repr: repr, commit: commit);

  /// Implements [setCell]. [path] is what `changed` names: the cell by default,
  /// or a type of a block of the row ([setBlockField]).
  void _setCell(
    String table,
    int row,
    String field,
    Object? value, {
    String? repr,
    bool commit = true,
    String? path,
  }) {
    final d = _doc;
    if (d == null) return;
    final rows = d.rows(table);
    if (row >= 0 && row < rows.length && _keeps(rows[row][field], value)) {
      if (repr != null && repr != rows[row]['$field\$']) {
        _present(d.withCellRepr(table, row, field, repr));
      }
      return;
    }
    _changed.add(path ?? '$table[$row].$field');
    _apply(d.withCell(table, row, field, value, repr: repr), commit: commit);
  }

  /// Replaces the rows of [table] (a matrix changed its cells): the server
  /// recalculates the document and rechecks the table.
  void setRows(String table, List<DocRow> rows) => setTables({table: rows});

  /// Replaces the rows of several tables in one change (a row of a matrix
  /// deleted with its row of `rowsTable`), so the server recalculates once and
  /// rechecks every one of them.
  void setTables(Map<String, List<DocRow>> tables) {
    final d = _doc;
    if (d == null || tables.isEmpty) return;
    var states = d.fieldStates;
    for (final table in tables.keys) {
      _dropTablePaths(table);
      _changed.add(table);
      states = states.withoutRowsOf(table);
    }
    _apply(
      d.copyWith(tables: {...d.tables, ...tables}, fieldStates: states),
      commit: true,
    );
  }

  /// Inserts an empty row (filled with field defaults) and returns its index.
  @override
  int addRow(String table, {int? at}) {
    final d = _doc;
    if (d == null) return -1;
    final tableMeta = meta.table(table);
    final row = <String, Object?>{
      for (final f in tableMeta?.fields ?? const <FieldMeta>[])
        if (f.defaultValue != null) f.name: f.defaultValue,
    };
    final index = at ?? d.rows(table).length;
    _dropTablePaths(table);
    _apply(d.withRowInserted(table, index, row), commit: false);
    return index.clamp(0, _doc!.rows(table).length - 1);
  }

  @override
  int copyRow(String table, int index) {
    final d = _doc;
    if (d == null) return -1;
    final rows = d.rows(table);
    if (index < 0 || index >= rows.length) return -1;
    _dropTablePaths(table);
    _changed.add(table);
    // A filled row changes the totals: the server recalculates the document and
    // rechecks the table rows.
    _apply(d.withRowInserted(table, index + 1, rows[index]), commit: true);
    return index + 1;
  }

  @override
  void removeRow(String table, int index) {
    final d = _doc;
    if (d == null) return;
    _dropTablePaths(table);
    _apply(d.withRowRemoved(table, index), commit: true);
  }

  @override
  void moveRow(String table, int from, int to) {
    final d = _doc;
    if (d == null) return;
    _dropTablePaths(table);
    _apply(d.withRowMoved(table, from, to), commit: false);
  }

  /// When a row is inserted, removed or moved, the row indexes of [table]
  /// shift, and its pending paths no longer name the same rows. The server then
  /// rechecks the rows on the next response without them.
  void _dropTablePaths(String table) =>
      _changed.removeWhere((p) => p.startsWith('$table['));

  /// Asks the server to recompute sums. Safe to call concurrently: only the
  /// response to the latest edit is applied, and only then the changed paths
  /// it was told about are dropped (a discarded answer leaves them for the
  /// next recalc).
  Future<void> recalc() async {
    final d = _doc;
    if (d == null) return;
    final seq = _editSeq;
    final changed = _changed.toList();
    _recalcInFlight++;
    _notify();
    try {
      final result = await api.docRecalc(d, changed: changed);
      if (seq == _editSeq && !busy) {
        _doc = result;
        // A rejection of this very edit stays (see [_refusedAt]).
        if (seq > _refusedAt) _actionError = null;
        _changed.removeAll(changed);
        if (result.choiceNotices.isNotEmpty) {
          onChoiceNotices?.call(result.choiceNotices);
        }
        await _runOnChange(changed);
      }
    } on Object catch (e) {
      if (seq == _editSeq && seq > _refusedAt) {
        _failed(e, 'doc.recalculate');
      }
    } finally {
      _recalcInFlight--;
      if (_recalcInFlight == 0) {
        _recalculated?.complete();
        _recalculated = null;
      }
      _notify();
    }
  }

  /// Runs the commands of the type marked [DocumentCommandMeta.onChange] for
  /// one of the [changed] paths, after the recalculation that told the server
  /// about them is applied. Each available command runs in its own request, in
  /// metadata order, before the recalculation counts as done (a save waits for
  /// both). A recalculation is requested only for an accepted value (Enter,
  /// Tab, a choice), so a command runs once per change, never per keystroke. An
  /// edit made meanwhile, or a failed command, stops the rest: the edit's own
  /// recalculation runs them again.
  Future<void> _runOnChange(List<String> changed) async {
    final commands = [
      for (final c in meta.commands)
        if (c.onChange.any(changed.contains)) c,
    ];
    var seq = _editSeq;
    for (final c in commands) {
      final d = _doc;
      if (_disposed || d == null || seq != _editSeq) return;
      if (!d.availableActions.isEnabled(c.method, orElse: false)) continue;
      if (await runCommand(c.method) == null) return;
      seq = _editSeq;
    }
  }

  // --- form commands ----------------------------------------------------------

  /// Runs a module form command (e.g. `inventory.count.fill`) by its [method]
  /// with the [params] it asked for. The server returns the changed document,
  /// which replaces the edited one. Nothing is saved, so the form stays dirty.
  /// Recalc responses to older edits are discarded. The server decides whether
  /// the command can run now (`availableActions`). A failure becomes the form's
  /// error, or with [rethrowErrors] is thrown to the caller (the parameters
  /// dialog shows it under its fields).
  Future<Document?> runCommand(
    String method, {
    Map<String, Object?> params = const {},
    bool rethrowErrors = false,
  }) async {
    final d = _doc;
    if (d == null || busy) return null;
    _actionError = null;
    final answer = await _call.run<FormCommandAnswer?>(() async {
      try {
        return await api.formCommand(method, d, params: params);
      } on Object catch (e) {
        if (rethrowErrors) rethrow;
        _failed(e, method);
        return null;
      }
    });
    final JsonMap given;
    switch (answer) {
      case null:
        return null;
      case FormCommandDocument(:final doc):
        _doc = doc;
        _dirty = true;
        _editSeq++;
        _notify();
        return doc;
      case FormCommandValues(:final header):
        given = header;
    }
    // A command that writes answers only the values it gave (a reserved
    // number): they go into the form as if typed, and the form is recalculated
    // as after typing.
    var changed = false;
    for (final MapEntry(:key, :value) in given.entries) {
      if (value == null) continue;
      setHeader(key, value, commit: false);
      changed = true;
    }
    if (changed) await recalc();
    return _doc;
  }

  // --- actions --------------------------------------------------------------

  Future<Document?> _action(
    String method,
    Future<Document> Function(Document d) run, {
    bool posting = false,
  }) async {
    final d = _doc;
    if (d == null || busy) return null;
    _actionError = null;
    return _call.run<Document?>(() async {
      try {
        final result = await run(d);
        _doc = result;
        _dirty = false;
        _staleOnServer = false;
        _editSeq++;
        revision++;
        // Saved, so the marks of the changes of a module are cleared.
        _forgetAssisted();
        return result;
      } on Object catch (e) {
        _failed(e, method, posting: posting);
        return null;
      }
    });
  }

  /// Checks the document against the LIVR rules of its type before a request
  /// (formats; required fields when [post]ing). Errors are shown immediately
  /// and nothing is sent. Returns `true` if the document passes.
  bool _passesRules({required bool post}) {
    final d = _doc;
    if (d == null || busy) return true;
    final messages = validateDocument(meta, d, post: post);
    if (messages.isEmpty) return true;
    final refusal = clientValidationError(messages);
    _failed(refusal, 'doc.save', posting: post);
    onLocalRefusal?.call('doc.save', refusal);
    _notify();
    return false;
  }

  /// «Записати». A posted document stays posted (it is re-posted).
  Future<Document?> save() async {
    await _settle();
    final posted = _doc?.isPosted ?? false;
    if (!_passesRules(post: posted)) return null;
    return _saved(
      await _action(
        'doc.save',
        (d) => api.docSave(d, post: d.isPosted),
        posting: posted,
      ),
    );
  }

  /// «Провести» (Ctrl+Enter): saves and posts in one call.
  Future<Document?> post() async {
    await _settle();
    if (!_passesRules(post: true)) return null;
    return _saved(
      await _action(
        'doc.save',
        (d) => api.docSave(d, post: true),
        posting: true,
      ),
    );
  }

  /// Before a write, the server must have answered every edit. This waits for
  /// the recalculation in flight and recalculates now any paths changed but not
  /// yet answered (a field edited and saved at once, Ctrl+S before its text is
  /// committed). `doc.recalculate {changed}` applies the links of the choice (a
  /// contract of a buyer just changed is cleared, a blank one filled), which
  /// `doc.save` does not: without this, changing the buyer and pressing Ctrl+S
  /// at once would keep the contract of the previous buyer. The posting rejects
  /// such a contract anyway; a draft would keep it with a warning.
  Future<void> _settle() async {
    if (_doc == null || busy) return;
    if (recalculation case final running?) await running;
    if (_changed.isNotEmpty) await recalc();
  }

  Document? _saved(Document? saved) {
    if (saved == null) return null;
    onSaved?.call(saved);
    // A blank field that the save filled itself (the contract got the «Основний
    // договір» of the counterparty, created when there was none) is reported
    // the way the links of a recalc report theirs.
    if (saved.choiceNotices.isNotEmpty) {
      onChoiceNotices?.call(saved.choiceNotices);
    }
    return saved;
  }

  /// «Розпровести».
  Future<Document?> unpost() =>
      _action('doc.unpost', (d) => api.docUnpost(d.id!));

  /// Toggles the deletion mark (the server unposts a posted document).
  Future<Document?> toggleDeletionMark() => _action(
    'doc.markDeleted',
    (d) => api.docMarkDeleted(d.id!, !d.deletionMark),
  );

  /// Returns a new draft copy dated [date] (the working date of a new
  /// document; `null` lets the server date it). Does not change this editor.
  Future<Document?> copy({String? date}) async {
    final d = _doc;
    if (d == null || d.isNew) return null;
    try {
      return await api.docCopy(d.id!, date: date);
    } on Object catch (e) {
      _failed(e, 'doc.copy');
      _notify();
      return null;
    }
  }

  void clearError() {
    _actionError = null;
    _notify();
  }

  // --- the changes of a module (`core/screen_edits.dart`) ------------

  /// Increments with every edit of the values (typed, by a command, by a
  /// module's change): what was read before it is no longer what the form
  /// shows.
  int get editSeq => _editSeq;

  /// The paths a module put into the form since it was last saved or
  /// opened (`counterparty`, `goods[1].qty`): the form marks them.
  Set<String> get assistedPaths => _assistedPaths;
  Set<String> _assistedPaths = const {};

  /// The state that undoing the last module change restores; `null` if there is
  /// nothing to undo.
  _AssistedUndo? _assistedUndo;

  /// Whether «Повернути, як було» is offered: only while the last module change
  /// is the last edit of the form. A later edit by the user, a save or a
  /// command removes the offer; the marks stay until the save.
  bool get canUndoAssisted {
    final u = _assistedUndo;
    return u != null && u.seq == _editSeq && !busy;
  }

  /// How many values the last change of a module put; who put them, in the
  /// module's words (`ScreenEdits.by`).
  int get assistedCount => _assistedUndo?.count ?? 0;
  String? get assistedBy => _assistedUndo?.by;

  /// Puts [next] into the form as an edit, changed and not saved. [next] is the
  /// document with a module's changes, already recalculated by the server as
  /// for a typed value (`doc.recalculate` with the paths changed). [marked] are
  /// the paths to mark, [count] is the number of values put, and [notices] is
  /// what the server's links cleared or filled (reported as for a typed value).
  void applyAssisted(
    Document next, {
    required Set<String> marked,
    required int count,
    String? by,
    List<ServerNotice> notices = const [],
  }) {
    final d = _doc;
    if (d == null) return;
    _assistedUndo = _AssistedUndo(
      doc: d,
      dirty: _dirty,
      changed: List.of(_changed),
      error: _actionError,
      marks: _assistedPaths,
      count: count,
      by: by,
      seq: _editSeq + 1,
      recalculating: _recalcInFlight > 0,
    );
    _assistedPaths = {..._assistedPaths, ...marked};
    _doc = next;
    _dirty = true;
    _editSeq++;
    // The answer that saw the pending paths is in [next].
    _changed.clear();
    _actionError = null;
    _notify();
    if (notices.isNotEmpty) onChoiceNotices?.call(notices);
  }

  /// «Повернути, як було» (Ctrl+Z): restores the form exactly as it was before
  /// the last module change, with the same document object, the same «changed»
  /// state, the same pending paths and error. Returns `false` if there is
  /// nothing to undo.
  bool undoAssisted() {
    final u = _assistedUndo;
    if (u == null || !canUndoAssisted) return false;
    _doc = u.doc;
    _dirty = u.dirty;
    _changed
      ..clear()
      ..addAll(u.changed);
    _actionError = u.error;
    _assistedPaths = u.marks;
    _assistedUndo = null;
    _editSeq++;
    _notify();
    // The response to an edit that the module's change overtook was dropped
    // (its sequence number moved on), so it is requested again, as it was about
    // to arrive.
    if (u.recalculating) unawaited(recalc());
    return true;
  }

  void _forgetAssisted() {
    _assistedPaths = const {};
    _assistedUndo = null;
  }
}

/// The state of a [DocumentEditor] before the last change of a module.
final class _AssistedUndo {
  const _AssistedUndo({
    required this.doc,
    required this.dirty,
    required this.changed,
    required this.error,
    required this.marks,
    required this.count,
    required this.by,
    required this.seq,
    required this.recalculating,
  });

  final Document doc;
  final bool dirty;
  final List<String> changed;
  final Object? error;
  final Set<String> marks;
  final int count;
  final String? by;

  /// [DocumentEditor.editSeq] right after the change: another edit moves it.
  final int seq;

  /// Whether a recalculation of an edit by the user was in flight: the change
  /// discards its response, and the undo requests it again.
  final bool recalculating;
}
