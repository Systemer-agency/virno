import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../format/decimal.dart';
import '../../json.dart';
import '../../models/document.dart' show DocRow;
import '../../models/field_states.dart';
import '../../models/meta.dart';
import '../../models/server_enums.g.dart' show ValueTone;
import '../../providers.dart' show catalogCodesProvider;
import '../../validation/validation_errors.dart';
import '../async_view/async_view.dart';
import '../ds/ds.dart';
import '../grid_sort.dart' show compareUk;
import '../input_mode/finger_long_press/finger_long_press.dart';
import '../input_mode/menu_click/menu_click.dart';
import '../input_mode/finger_tap/finger_tap.dart';
import '../overflow_text/overflow_text.dart';
import '../page_frame/compact_window.dart';
import '../pickers/pickers.dart';
import 'matrix_cell_dialog/matrix_cell_dialog.dart';
import 'matrix_cells.dart';
import '../actions/app_commands.dart';
import '../actions/action_menu/action_menu.dart';
import '../table_selection/table_selection.dart';
import '../typed_ahead.dart' show keepTypedKey;

export 'matrix_cells.dart' show MatrixCells, MatrixKey, matrixWeekdays;

/// A frozen column of a row, either beside its name (a column of the row, «Таб.
/// №») or after the matrix (a total, «Разом», «Відпрацьовано днів»).
class _Frozen {
  const _Frozen({
    required this.label,
    required this.valueOf,
    this.rawOf,
    this.numeric = true,
  });

  final String label;

  /// The text of the column in the row [row].
  final String Function(MatrixKey row) valueOf;

  /// The column's value in row [row] as the server sent it, for sorting; `null`
  /// means sort by [valueOf].
  final Object? Function(MatrixKey row)? rawOf;

  /// Right-aligned tabular figures.
  final bool numeric;
}

/// A line under the rows: a value per column («Разом» of the column, the
/// norm of a day).
class _Footer {
  const _Footer({required this.label, required this.valueOf});

  final String label;
  final String Function(MatrixKey col) valueOf;
}

/// The design-system tone used to show a value from the server.
StatusTone _statusTone(ValueTone tone) => switch (tone) {
  ValueTone.success => StatusTone.success,
  ValueTone.warning => StatusTone.warning,
  ValueTone.error => StatusTone.error,
  ValueTone.info => StatusTone.info,
  ValueTone.neutral => StatusTone.neutral,
};

/// A table part whose model describes it as a matrix (`TableMeta.shape` of kind
/// `MATRIX`, `MatrixShape {rowsBy, colsBy, value}`): the rows of the grid are
/// the values of `rowsBy`, the columns those of `colsBy`, and a cell shows
/// `value` (and its typed `details`) of the table rows that fall in it. The
/// table rows remain the data: every change passes the new table rows to
/// [onChanged].
///
/// What the grid shows around the cells comes from the metadata and the server
/// ([MatrixShape] options, [info], that is the document's
/// `matrixInfo.<table>`): the rows are those of [MatrixInfo.rowInfo] (including
/// a row without values), then those of the cells; the columns of a row
/// ([MatrixShape.rowColumns]) are beside its name, and its totals
/// ([MatrixShape.rowTotals]) after the matrix; a column whose
/// [MatrixShape.workingAttribute] is `false` is shaded, its attributes form its
/// tooltip, and a numeric attribute (the norm of a day) is a line under the
/// rows; a cell with a row marked by [MatrixShape.emphasis] is bold, and a
/// value of [MatrixShape.valueTones] has its tone. Every total comes from the
/// server: the grid adds nothing up.
///
/// Frozen: the column of the rows on the left, the header on top, the totals on
/// the right, the footer under the rows. When the totals on the right would
/// leave less than a week of columns in sight (the seven totals of the
/// timesheet at 1280), they scroll after the columns instead. The columns fill
/// the width and scroll horizontally when they do not fit; the rows scroll
/// vertically. The grid fills the space it is given.
///
/// Keys: arrows, Home / End, PgUp / PgDn, Ctrl+Home / Ctrl+End, Tab / Shift+Tab
/// move the cursor; typing starts editing in the line above the grid (Enter and
/// Tab save and move right, ↑ / ↓ save and move, Esc cancels). Enter / F2 opens
/// every field of the cell in a dialog when the cell has details or several
/// rows, and otherwise edits it. Del / Backspace clear the **cell**, or every
/// cell of the selected range, and a value typed with a range selected goes
/// into every cell of it. Shift+Space selects the whole row (like a click on
/// its «№»), and Del on whole rows deletes them after a question: their cells
/// and their rows of [MatrixShape.rowsTable] in one change
/// ([MatrixGrid.onRowsRemoved]). Ins adds a row (the value of `rowsBy` from its
/// picker, as in a form), and F9 adds a row for another value with a copy of
/// the current row's cells. A number typed where the value is a closed list
/// goes to the first numeric field of the cell, and a code typed in the Latin
/// layout is recognized ([MatrixCells.parse]); the codes that fit what is typed
/// are shown beside the editor. A click on the header of the names, a column or
/// a total of a row sorts by it.
///
/// A cell the server hides (`fieldStates`) is blank, and one it locks is
/// read-only.
///
/// The messages of a failed save ([errors]) appear on the cells: an error of
/// any field of a table-part row (or of the row as a whole) marks the cell the
/// row falls into; its text is the tooltip of the cell and goes to the line
/// above the grid while the cursor is there, and the dialog of the cell shows
/// it under its field. [MatrixGridState.focusCell] takes the cursor and the
/// focus to the cell of a row; [MatrixGrid.unshown] gives the errors that no
/// cell shows, for the banner of the form.
class MatrixGrid extends ConsumerStatefulWidget {
  const MatrixGrid({
    super.key,
    required this.table,
    required this.rows,
    required this.onChanged,
    this.values = const {},
    this.states = FieldStates.empty,
    this.errors = ValidationErrors.none,
    this.readOnly = false,
    this.org,
    this.choice,
    this.info,
    this.autofocus = false,
    this.focusNode,
    this.listedTable,
    this.listedRows = const [],
    this.onRowsRemoved,
    this.onChromeHeight,
  });

  /// The table part; its `shape` is a matrix.
  final TableMeta table;

  /// The rows of the table part (as the document holds them).
  final List<DocRow> rows;

  /// The new rows of the table after a change.
  final ValueChanged<List<DocRow>> onChanged;

  /// The header of the document: the month of `colsFrom` and the conditions.
  final JsonMap values;

  /// The server's state of the cells.
  final FieldStates states;

  /// The messages of the last failed save (the same ones a `TableSectionGrid`
  /// gets): those for the rows of [table] appear on the cells.
  final ValidationErrors errors;
  final bool readOnly;
  final String? org;

  /// The context of the `rowsBy` picker (Ins).
  final ChoiceRequest Function(FieldMeta field)? choice;

  /// The server's figures for the matrix (`matrixInfo.<table>` of the
  /// document); `null` if there are none (a type that declares none, a new
  /// document before its first answer).
  final MatrixInfo? info;

  final bool autofocus;
  final FocusNode? focusNode;

  /// The table part named by [MatrixShape.rowsTable] («Працівники» of the
  /// timesheet), whose rows give the rows of the matrix by `rowsBy`; `null` if
  /// there is none.
  final TableMeta? listedTable;

  /// The rows of [listedTable] (as the document holds them).
  final List<DocRow> listedRows;

  /// Called after a confirmed Del on whole rows with the new rows of [table]
  /// (without the cells of those rows) and of [listedTable] (without those
  /// rows), as one change of the document. With `null` the rows are not deleted
  /// and Del clears their cells.
  final void Function(List<DocRow> rows, List<DocRow> listedRows)?
  onRowsRemoved;

  /// Called with the laid-out height of everything in the grid except its rows
  /// (the line above the grid, the header with two lines of days, the footer
  /// lines, the scrollbar) whenever it changes. The form keeps that and
  /// `DsForm.tableBudgetRows` rows in sight (the `header` of
  /// `DsForm.tableInSightFor`), as it does with the header of a
  /// `TableSectionGrid`.
  final ValueChanged<double>? onChromeHeight;

  @override
  ConsumerState<MatrixGrid> createState() => MatrixGridState();

  /// The errors of [errors] in rows of the matrix [table] that no cell shows: a
  /// row without the value of `rowsBy` or `colsBy`, a row past the last one, a
  /// date outside the month of `colsFrom` ([values] is the header). The banner
  /// of the form must show them, or they are lost.
  static List<ValidationError> unshown(
    TableMeta table,
    List<DocRow> rows,
    ValidationErrors errors, {
    JsonMap values = const {},
  }) {
    final mine = errors.forTable(table.name);
    if (mine.isEmpty) return const [];
    final cells = MatrixCells(table, rows);
    final cols = {for (final c in cells.colKeys(values)) c.value};
    return [
      for (final e in mine)
        if (cells.placeOf(e.row!) case final place
            when place == null || !cols.contains(place.$2))
          e,
    ];
  }
}

class MatrixGridState extends ConsumerState<MatrixGrid> {
  /// Width of the frozen column of row names: room for a full name.
  static const _labelWidth = 5 * DsGrid.rowNumberWidth;

  /// The narrowest column of the matrix: two digits and a letter.
  static const _minColWidth = DsSize.control + DsSpace.xs;

  /// Width of a frozen total column.
  static const _totalWidth = DsSize.buttonMinWidth;

  /// The number of matrix columns kept in sight beside frozen totals: a week of
  /// days. When the totals leave less, they scroll after the columns.
  static const _columnsInSight = 7;

  /// The totals scroll after the columns of the matrix (a narrow window,
  /// many totals: the timesheet at 1280) instead of standing on the right.
  bool _totalsScroll = false;

  final _vScroll = ScrollController();
  final _hScroll = ScrollController();
  final _editController = TextEditingController();
  final _editFocus = GridEditorFocus(debugLabel: 'matrix-cell-editor');
  FocusNode? _ownFocus;

  int _row = 0;
  int _col = 0;
  bool _editing = false;
  bool _busy = false;
  double _colWidth = _minColWidth;

  /// The widths of the total columns from the last layout.
  List<double> _totalWidths = const [];

  /// The widths of the columns of a row beside its name, from the last layout.
  List<double> _leadingWidths = const [];

  /// The width of the widest cell value plus the padding of a cell (only the
  /// longest texts are measured, since with tabular figures a longer one is
  /// never narrower).
  double _valuesWidth(
    BuildContext context,
    List<MatrixKey> rows,
    List<MatrixKey> cols,
  ) {
    final texts = [
      for (final r in rows)
        for (final c in cols)
          if (_visible(r.value, c.value)) cells.textOf(r.value, c.value),
    ];
    if (texts.isEmpty) return 0;
    final longest = texts.fold<int>(0, (m, t) => t.length > m ? t.length : m);
    return GridStyle.cellWidth(context, [
      for (final t in texts)
        if (t.length >= longest - 1) t,
    ], numeric: true);
  }

  double _colsViewport = 0;

  /// Where a theme paints its vertical rules (`GridStyle.columnEdges`): between
  /// the frozen columns, around the matrix columns and between the totals of
  /// the header and of a row; the matrix cells have their own lines. The first
  /// footer cell spans the frozen columns ([_footerEdges]).
  List<double> _edges = const [];
  List<double> _footerEdges = const [];
  bool? _ascending;

  /// Deleted rows (Del on whole rows) that the server's figures
  /// ([MatrixGrid.info]) still list: hidden until new figures arrive.
  final _removed = <String>{};

  /// Every row the grid has shown, in the order they came (rows added
  /// with Ins among them).
  final _order = <MatrixKey>[];

  FocusNode get focusNode =>
      widget.focusNode ?? (_ownFocus ??= FocusNode(debugLabel: 'matrix'));

  MatrixCells get cells => _cells ??= _cellsOf(widget.rows);
  MatrixCells? _cells;

  MatrixCells _cellsOf(List<DocRow> rows) =>
      MatrixCells(widget.table, rows, info: widget.info, codes: _codes);

  /// The catalog codes for a value that stores the code of an item (`codeOf`),
  /// as last loaded.
  List<EnumValue> _codes = const [];

  /// Watches the catalog codes of the value (`codeOf`): typed codes are read
  /// and offered against them.
  void _watchCodes() {
    final type = widget.table.field(widget.table.shape.matrix!.value)?.codeOf;
    final codes = type == null
        ? const <EnumValue>[]
        : ref.watch(catalogCodesProvider(type)).value ?? const <EnumValue>[];
    if (!identical(codes, _codes)) {
      _codes = codes;
      _cells = null;
    }
  }

  /// The rows of the grid in display order. A row stays where it first appeared
  /// for the life of the grid: clearing its first cell, or all of them, does
  /// not move or drop it under the cursor.
  List<MatrixKey> get rowKeys {
    for (final k in cells.rowKeys()) {
      if (_removed.contains(k.value)) continue;
      final at = _order.indexWhere((o) => o.value == k.value);
      if (at < 0) {
        _order.add(k);
      } else {
        _order[at] = k;
      }
    }
    final all = [..._order];
    final asc = _ascending;
    if (asc == null) return all;
    final by = _sortBy;
    final frozen = [..._leading, ..._totals];
    final column = by == null || by >= frozen.length ? null : frozen[by];
    int cmp(MatrixKey a, MatrixKey b) {
      if (column == null) return compareUk(a.label, b.label);
      final x = column.rawOf?.call(a) ?? column.valueOf(a);
      final y = column.rawOf?.call(b) ?? column.valueOf(b);
      if (column.numeric) {
        final dx = Decimal.tryParse('$x');
        final dy = Decimal.tryParse('$y');
        if (dx != null && dy != null) return dx.compareTo(dy);
        if (dx != null || dy != null) return dx == null ? -1 : 1;
      }
      return compareUk('$x', '$y');
    }

    return all..sort((a, b) => asc ? cmp(a, b) : cmp(b, a));
  }

  /// The columns of the grid.
  List<MatrixKey> get colKeys => cells.colKeys(widget.values);

  int get row => _row;
  int get col => _col;
  bool get editing => _editing;

  /// How many matrix columns are fully visible beside the frozen parts (at the
  /// start of the scroll).
  int get columnsInSight =>
      _colWidth <= 0 ? 0 : (_colsViewport / _colWidth + 0.01).floor();

  /// Whether the totals scroll after the columns instead of sitting on the
  /// right (too little room for [_columnsInSight] columns beside them).
  bool get totalsScroll => _totalsScroll;

  /// The values of `rowsBy` and `colsBy` (the employee and the day) of the cell
  /// under the cursor while the grid or the editor of a cell has the keyboard;
  /// `null` when the keyboard is elsewhere. The form takes the keyboard back
  /// there after the first save of a document gives it its own address
  /// ([focusAt]).
  (String, String)? get focusedKeys {
    if (!(focusNode.hasFocus || _editFocus.hasFocus)) return null;
    final (r, c) = (currentRow, currentCol);
    if (r == null || c == null) return null;
    return (r.value, c.value);
  }

  /// Moves the cursor to the cell of row [row] and column [col] (the values of
  /// `rowsBy` and `colsBy`) and puts the keyboard in the grid; if the grid no
  /// longer shows that cell, the cursor stays where it is.
  void focusAt(String row, String col) {
    final r = rowKeys.indexWhere((k) => k.value == row);
    final c = colKeys.indexWhere((k) => k.value == col);
    if (r >= 0 && c >= 0) select(r, c);
    focusNode.requestFocus();
  }

  /// The row and the column under the cursor.
  MatrixKey? get currentRow {
    final rows = rowKeys;
    return rows.isEmpty ? null : rows[_row.clamp(0, rows.length - 1)];
  }

  MatrixKey? get currentCol {
    final cols = colKeys;
    return cols.isEmpty ? null : cols[_col.clamp(0, cols.length - 1)];
  }

  /// The columns of a row beside its name ([MatrixShape.rowColumns]).
  List<_Frozen> get _leading => [
    for (final f in cells.shape.rowColumns)
      _Frozen(
        label: f.label,
        valueOf: (r) => cells.rowFigure(r.value, f),
        rawOf: (r) => cells.rowValue(r.value, f),
        numeric: f.kind.isNumeric,
      ),
  ];

  /// The totals of a row: the server's ([MatrixShape.rowTotals]).
  List<_Frozen> get _totals => [
    for (final f in cells.shape.rowTotals)
      _Frozen(
        label: f.label,
        valueOf: (r) => cells.rowFigure(r.value, f),
        rawOf: (r) => cells.rowValue(r.value, f),
        numeric: f.kind.isNumeric,
      ),
  ];

  /// The lines under the rows: a numeric attribute of the columns each (the
  /// norm of a day, the hours of a day of the shifts).
  List<_Footer> get _footers => [
    for (final f in cells.shape.colAttributes)
      if (f.kind.isNumeric)
        _Footer(label: f.label, valueOf: (c) => cells.colFigure(c.value, f)),
  ];

  /// The row sort: `null` sorts by the names; otherwise by the frozen column at
  /// that index among the columns of a row and the totals.
  int? _sortBy;

  /// The messages of the cells (`rowsBy`, `colsBy`), one per line: every error
  /// of a table-part row goes on the cell the row falls in, whichever field of
  /// the row it names.
  Map<(String, String), String> get _cellErrors =>
      _cellErrorsCache ??= _collectCellErrors();
  Map<(String, String), String>? _cellErrorsCache;

  Map<(String, String), String> _collectCellErrors() {
    final out = <(String, String), List<String>>{};
    for (final e in widget.errors.forTable(widget.table.name)) {
      final place = cells.placeOf(e.row!);
      if (place == null) continue;
      final list = out.putIfAbsent(place, () => []);
      if (!list.contains(e.message)) list.add(e.message);
    }
    return {for (final e in out.entries) e.key: e.value.join('\n')};
  }

  /// The messages of the rows in cell [row] × [col], by field and in the cell's
  /// row order, for its dialog. An error about a whole row, or about a field
  /// the dialog does not show, appears under the value.
  List<Map<String, String>> _entryErrors(String row, String col) {
    final names = {for (final f in cells.cellFields) f.name};
    final errors = widget.errors.forTable(widget.table.name);
    return [
      for (final i in cells.indexesOf(row, col))
        () {
          final out = <String, List<String>>{};
          for (final e in errors) {
            if (e.row != i) continue;
            final column = e.column;
            final field = column != null && names.contains(column)
                ? column
                : cells.valueField.name;
            final list = out.putIfAbsent(field, () => []);
            if (!list.contains(e.message)) list.add(e.message);
          }
          return {for (final e in out.entries) e.key: e.value.join('\n')};
        }(),
    ];
  }

  @override
  void initState() {
    super.initState();
    _hScroll.addListener(_onHScroll);
  }

  @override
  void didUpdateWidget(MatrixGrid oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.rows, widget.rows) ||
        !identical(oldWidget.info, widget.info) ||
        oldWidget.table != widget.table) {
      _cells = null;
      _cellErrorsCache = null;
    }
    if (!identical(oldWidget.info, widget.info)) _removed.clear();
    if (!identical(oldWidget.errors, widget.errors)) _cellErrorsCache = null;
  }

  @override
  void dispose() {
    _hScroll.removeListener(_onHScroll);
    _vScroll.dispose();
    _hScroll.dispose();
    _editController.dispose();
    _editFocus.dispose();
    _ownFocus?.dispose();
    super.dispose();
  }

  void _onHScroll() => setState(() {});

  double get _hOffset => _hScroll.hasClients ? _hScroll.offset : 0;

  // ---- the state of a cell ------------------------------------------------

  /// Whether the cell shows its value: the server may hide the value of a
  /// row of the cell.
  bool _visible(String row, String col) {
    for (final i in cells.indexesOf(row, col)) {
      final v = widget.states.viewOfCell(
        widget.table,
        i,
        cells.valueField,
        widget.values,
        widget.rows[i],
      );
      if (!v.visible) return false;
    }
    return true;
  }

  /// Whether the cell can be changed: the grid, the table and every row of the
  /// cell must be editable.
  bool _editable(String row, String col) {
    if (widget.readOnly || widget.states.isTableReadOnly(widget.table.name)) {
      return false;
    }
    for (final i in cells.indexesOf(row, col)) {
      final v = widget.states.viewOfCell(
        widget.table,
        i,
        cells.valueField,
        widget.values,
        widget.rows[i],
      );
      if (!v.visible || v.readOnly) return false;
    }
    return !cells.valueField.readOnly;
  }

  bool get _canAddRows =>
      !widget.readOnly &&
      !widget.states.isTableReadOnly(widget.table.name) &&
      cells.rowField.refType != null;

  // ---- moving -------------------------------------------------------------

  /// Puts the cursor on the row [row] (displayed order) and column [col].
  void select(int row, int col) {
    final rows = rowKeys.length;
    final cols = colKeys.length;
    if (rows == 0 || cols == 0) return;
    setState(() {
      _row = row.clamp(0, rows - 1);
      _col = col.clamp(0, cols - 1);
    });
    _ensureVisible();
  }

  void _ensureVisible() {
    if (_vScroll.hasClients) {
      final top = _row * DsGridSize.of(context).row;
      final bottom = top + DsGridSize.of(context).row;
      final p = _vScroll.position;
      if (top < p.pixels) {
        _vScroll.jumpTo(top);
      } else if (bottom > p.pixels + p.viewportDimension) {
        _vScroll.jumpTo(
          math.min(p.maxScrollExtent, bottom - p.viewportDimension),
        );
      }
    }
    if (_hScroll.hasClients && _colsViewport > 0) {
      final left = _col * _colWidth;
      final right = left + _colWidth;
      final p = _hScroll.position;
      if (left < p.pixels) {
        _hScroll.jumpTo(left);
      } else if (right > p.pixels + _colsViewport) {
        _hScroll.jumpTo(math.min(p.maxScrollExtent, right - _colsViewport));
      }
    }
  }

  int get _pageRows {
    if (!_vScroll.hasClients) return 10;
    return math.max(
      1,
      (_vScroll.position.viewportDimension / DsGridSize.of(context).row)
              .floor() -
          1,
    );
  }

  /// The next (or previous) cell for Tab; `null` past the last cell.
  (int, int)? _step(int row, int col, {bool back = false}) {
    final cols = colKeys.length;
    var r = row;
    var c = col + (back ? -1 : 1);
    if (c >= cols) {
      r++;
      c = 0;
    } else if (c < 0) {
      r--;
      c = cols - 1;
    }
    if (r < 0 || r >= rowKeys.length) return null;
    return (r, c);
  }

  /// Moves the cursor and the focus to the cell that table-part row [row] falls
  /// in, for the first error after a failed save. Every [field] of a row is in
  /// its cell, so the field does not move the cursor; for a row that no cell
  /// shows, the cursor stays where it is and the grid gets the focus.
  void focusCell(int row, String? field) {
    if (cells.placeOf(row) case (final r, final c)) {
      final at = rowKeys.indexWhere((k) => k.value == r);
      final col = colKeys.indexWhere((k) => k.value == c);
      if (at >= 0 && col >= 0) select(at, col);
    }
    focusNode.requestFocus();
  }

  // ---- changing -----------------------------------------------------------

  void _setCell(MatrixKey row, MatrixKey col, List<JsonMap> entries) =>
      widget.onChanged(cells.withCell(row, col.value, _byHand(entries)));

  /// [entries] as the accountant typed or chose them: each carries the flag of
  /// a value changed by hand ([MatrixShape.emphasis], «Змінено вручну» of the
  /// timesheet) if the matrix has one. The server keeps such a value through
  /// «Заповнити» (`FilledTable::flagged`), even on a day where the fill gives
  /// nothing (a sick leave typed on a weekend is not lost).
  List<JsonMap> _byHand(List<JsonMap> entries) =>
      switch (cells.shape.emphasis) {
        final flag? => [
          for (final e in entries) {...e, flag: true},
        ],
        null => entries,
      };

  /// The cells of the selected range (more than one cell), the cursor's
  /// otherwise; whole rows are their cells of the matrix.
  List<(MatrixKey, MatrixKey)> get _targetCells {
    final rows = rowKeys;
    final cols = colKeys;
    final range = _range.rangeOr(_cursor, rows.length, cols.length);
    if (range == null) return const [];
    return [
      for (final r in range.rows)
        if (r >= 0 && r < rows.length)
          for (final c in range.columns)
            if (c >= 0 && c < cols.length) (rows[r], cols[c]),
    ];
  }

  /// Puts [entries] into every cell of [targets] that can be changed, at once.
  /// With [clear], a cell that already has rows gets [clear] instead (an empty
  /// value changed by hand, [clearCell]).
  void _setCells(
    List<(MatrixKey, MatrixKey)> targets,
    List<JsonMap> entries, {
    JsonMap? clear,
  }) {
    var rows = widget.rows;
    var changed = false;
    for (final (r, c) in targets) {
      if (!_editable(r.value, c.value)) continue;
      final at = _cellsOf(rows);
      final had = at.cellOf(r.value, c.value);
      final put = clear != null && had.isNotEmpty ? [clear] : entries;
      final now = [for (final x in had) at.entryText(x)];
      final next = [for (final e in put) at.entryText(e)];
      // The same value means no change, unless typing over it marks it «changed
      // by hand» when it was not before (a mark set by the fill, typed again).
      final flag = cells.shape.emphasis;
      final flagged =
          flag == null || put.isEmpty || had.every((x) => x[flag] == true);
      if (now.join('/') == next.join('/') && flagged) continue;
      rows = at.withCell(r, c.value, put);
      changed = true;
    }
    if (changed) widget.onChanged(rows);
  }

  /// Delete: clears the current cell, or every cell of the selected range. With
  /// the flag of a value changed by hand ([MatrixShape.emphasis], «Змінено
  /// вручну» of the timesheet), a cell that held a value keeps one row with no
  /// value and the flag: the accountant cleared it, so the server's «Заповнити»
  /// leaves it empty (`FilledTable::flagged`; without that row the fill would
  /// put the mark of the schedule back). Without the flag the cell has no rows.
  void clearCell() => _setCells(
    _targetCells,
    const [],
    clear: switch (cells.shape.emphasis) {
      final flag? => {flag: true},
      null => null,
    },
  );

  /// The selected rows when the selection holds whole rows (Shift+Space, a
  /// click on «№», Ctrl+A); empty otherwise.
  List<MatrixKey> get _wholeRows {
    final v = _range.value;
    final rows = rowKeys;
    if (v == null || !v.wholeRows || rows.isEmpty) return const [];
    final range = _range.rangeOr(_cursor, rows.length, colKeys.length);
    if (range == null) return const [];
    return [
      for (final r in range.rows)
        if (r >= 0 && r < rows.length) rows[r],
    ];
  }

  bool get _canRemoveRows =>
      widget.onRowsRemoved != null &&
      !widget.readOnly &&
      !widget.states.isTableReadOnly(widget.table.name) &&
      !switch (widget.listedTable) {
        final t? => widget.states.isTableReadOnly(t.name),
        null => false,
      };

  /// Del on whole rows: after a question («Скасувати» has the focus), deletes
  /// the rows, with all their cells and their rows of [MatrixGrid.listedTable],
  /// in one change. A row with a cell the server locks stays, with a message.
  Future<void> removeRows() async {
    final keys = _wholeRows;
    if (keys.isEmpty || !_canRemoveRows || _busy) return;
    final locked = [
      for (final r in keys)
        if (colKeys.any(
          (c) =>
              cells.indexesOf(r.value, c.value).isNotEmpty &&
              !_editable(r.value, c.value),
        ))
          r.label,
    ];
    if (locked.isNotEmpty) {
      showSnack(
        context,
        'Рядок «${locked.first}» має дні, які не можна змінити: '
        'рядок не видалено',
        tone: StatusTone.error,
      );
      return;
    }
    final listed = widget.listedTable;
    final names = keys.map((k) => '«${k.label}»').join(', ');
    final one = keys.length == 1;
    final where = listed == null
        ? ''
        : one
        ? ' і його рядок таблиці «${listed.label}»'
        : ' і їхні рядки таблиці «${listed.label}»';
    _busy = true;
    final bool ok;
    try {
      ok = await showConfirmDialog(
        context,
        key: const Key('matrix-remove-rows'),
        title: one ? 'Видалити рядок' : 'Видалити рядки (${keys.length})',
        message: one
            ? 'Буде видалено всі ${widget.table.label.toLowerCase()} '
                  'рядка $names$where.'
            : 'Буде видалено всі ${widget.table.label.toLowerCase()} '
                  'рядків $names$where.',
        confirmLabel: 'Видалити',
        destructive: true,
      );
    } finally {
      _busy = false;
    }
    if (!mounted) return;
    focusNode.requestFocus();
    if (!ok) return;
    final gone = {for (final k in keys) k.value};
    final rowsBy = cells.shape.rowsBy;
    final rows = cells.withoutRows(gone);
    final listedRows = [
      for (final r in widget.listedRows)
        if (!gone.contains(r[rowsBy]?.toString())) r,
    ];
    setState(() {
      _removed.addAll(gone);
      _order.removeWhere((k) => gone.contains(k.value));
      _range.clear();
    });
    widget.onRowsRemoved!(rows, listedRows);
    select(_row, _col);
  }

  /// F9: adds a row for another value of `rowsBy` (from its picker) with a copy
  /// of the values of every cell of the current row; the cells the chosen row
  /// already had are replaced. Every copied value counts as changed by hand
  /// ([_byHand]), whatever its source was, since the accountant put it there.
  Future<void> copyRow() async {
    final from = currentRow;
    if (from == null || !_canAddRows || _busy) return;
    final to = await _pickRow();
    if (to == null || to.value == from.value) return;
    var rows = widget.rows;
    for (final c in colKeys) {
      final at = _cellsOf(rows);
      final source = at.cellOf(from.value, c.value);
      final target = at.indexesOf(to.value, c.value);
      if (source.isEmpty && target.isEmpty) continue;
      rows = at.withCell(
        to,
        c.value,
        _byHand([
          for (final r in source)
            {
              for (final f in at.typedFields)
                if (r.containsKey(f.name)) f.name: r[f.name],
            },
        ]),
      );
    }
    widget.onChanged(rows);
    _showRow(to);
  }

  void _startEdit(String initial) {
    final r = currentRow;
    final c = currentCol;
    if (r == null || c == null || !_editable(r.value, c.value)) return;
    setState(() => _editing = true);
    _editController.value = TextEditingValue(
      text: initial,
      selection: TextSelection.collapsed(offset: initial.length),
    );
    _editFocus.requestFocus();
  }

  /// Whether a cell holds one number and nothing else, so that the on-screen
  /// digit keyboard suits it.
  bool get _numberOnly =>
      cells.numeric && cells.typedFields.length == 1 && !cells.shape.multiple;

  void _cancelEdit() {
    setState(() => _editing = false);
    focusNode.requestFocus();
  }

  /// Saves what was typed; on success moves by [move] (rows, columns).
  /// Returns whether the text was taken.
  bool _commitEdit({(int, int)? move}) {
    final r = currentRow;
    final c = currentCol;
    if (r == null || c == null) return false;
    final List<JsonMap> entries;
    try {
      entries = cells.parse(_editController.text);
    } on FormatException catch (e) {
      showSnack(context, e.message, tone: StatusTone.error);
      return false;
    }
    // With a range selected the value goes into each of its cells, and then the
    // range is finished (a move without Shift drops it).
    _setCells(_targetCells, _byHand(entries));
    setState(() {
      _editing = false;
      _range.clear();
    });
    focusNode.requestFocus();
    if (move case (final dr, final dc)) {
      if (dr == 0 && dc != 0) {
        final step = _step(_row, _col, back: dc < 0);
        if (step != null) select(step.$1, step.$2);
      } else {
        select(_row + dr, _col + dc);
      }
    }
    return true;
  }

  /// Enter / F2: opens every field of the cell in a dialog when the cell has
  /// details or several rows; otherwise starts editing with the current text.
  Future<void> _openCell() async {
    final r = currentRow;
    final c = currentCol;
    if (r == null || c == null || _busy) return;
    final editable = _editable(r.value, c.value);
    final shape = cells.shape;
    if (shape.details.isEmpty && !shape.multiple) {
      if (editable) _startEdit(cells.textOf(r.value, c.value));
      return;
    }
    _busy = true;
    try {
      final result = await showMatrixCellDialog(
        context,
        title: '${r.label}: ${c.tooltip ?? c.label}',
        fields: cells.cellFields,
        entries: cells.cellOf(r.value, c.value),
        errors: _entryErrors(r.value, c.value),
        multiple: shape.multiple,
        readOnly: !editable,
        org: widget.org,
      );
      if (!mounted) return;
      focusNode.requestFocus();
      if (result != null && editable) _setCell(r, c, result);
    } finally {
      _busy = false;
    }
  }

  /// Ins: adds a row to the matrix, with the value of `rowsBy` from its picker.
  Future<void> addRow() async {
    if (!_canAddRows || _busy) return;
    final row = await _pickRow();
    if (row != null) _showRow(row);
  }

  /// Picks a value of `rowsBy` with its picker; the focus comes back to the
  /// grid. `null` if nothing was chosen.
  Future<MatrixKey?> _pickRow() async {
    final f = cells.rowField;
    _busy = true;
    try {
      final choice = await pickReference(
        context,
        refType: f.refType!,
        refKind: f.refKind,
        org: widget.org,
        choice: widget.choice?.call(f),
      );
      if (!mounted) return null;
      focusNode.requestFocus();
      return choice == null
          ? null
          : MatrixKey(choice.id, label: choice.display);
    } finally {
      _busy = false;
    }
  }

  /// The cursor on the row [row], added after the others when new.
  void _showRow(MatrixKey row) {
    if (!mounted) return;
    final at = rowKeys.indexWhere((k) => k.value == row.value);
    if (at < 0) {
      setState(() => _order.add(row));
      select(rowKeys.indexWhere((k) => k.value == row.value), 0);
    } else {
      select(at, _col);
    }
  }

  // ---- keys ---------------------------------------------------------------

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final keyboard = HardwareKeyboard.instance;
    if (_editing) return _onKeyWhileEditing(event);
    if (AppCommands.isCreate(event)) {
      unawaited(addRow());
      return KeyEventResult.handled;
    }
    if (rowKeys.isEmpty || colKeys.isEmpty) return KeyEventResult.ignored;
    if (key == LogicalKeyboardKey.f9 &&
        !keyboard.isControlPressed &&
        !keyboard.isShiftPressed &&
        !keyboard.isAltPressed &&
        _canAddRows) {
      unawaited(copyRow());
      return KeyEventResult.handled;
    }
    // Shift+Space: the row whole, as a click of its «№»
    if (key == LogicalKeyboardKey.space &&
        keyboard.isShiftPressed &&
        !keyboard.isControlPressed &&
        !keyboard.isAltPressed) {
      setState(() => _range.rows(_row));
      return KeyEventResult.handled;
    }
    // The copying: Ctrl+C, Ctrl+Shift+C, Ctrl+A, Shift+arrows; a
    // move without Shift drops the range.
    if (_selectionKey(node, event) case final result?) return result;
    if (keyboard.isControlPressed) {
      if (key == LogicalKeyboardKey.home) {
        select(0, _col);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.end) {
        select(rowKeys.length - 1, _col);
        return KeyEventResult.handled;
      }
      // Ctrl+S, Ctrl+Enter, Ctrl+P belong to the form around the grid.
      return KeyEventResult.ignored;
    }
    if (keyboard.isAltPressed || keyboard.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final moves = {
      LogicalKeyboardKey.arrowDown: (_row + 1, _col),
      LogicalKeyboardKey.arrowUp: (_row - 1, _col),
      LogicalKeyboardKey.arrowRight: (_row, _col + 1),
      LogicalKeyboardKey.arrowLeft: (_row, _col - 1),
      LogicalKeyboardKey.home: (_row, 0),
      LogicalKeyboardKey.end: (_row, colKeys.length - 1),
      LogicalKeyboardKey.pageDown: (_row + _pageRows, _col),
      LogicalKeyboardKey.pageUp: (_row - _pageRows, _col),
    };
    if (moves[key] case (final r, final c)) {
      select(r, c);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.tab) {
      final next = _step(_row, _col, back: keyboard.isShiftPressed);
      if (next == null) return KeyEventResult.ignored; // leave the grid
      select(next.$1, next.$2);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.delete ||
        key == LogicalKeyboardKey.backspace) {
      if (_wholeRows.isNotEmpty && _canRemoveRows) {
        unawaited(removeRows());
      } else {
        clearCell();
      }
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter ||
        key == LogicalKeyboardKey.f2) {
      unawaited(_openCell());
      return KeyEventResult.handled;
    }
    final ch = event.character;
    if (ch != null &&
        ch.isNotEmpty &&
        ch.trim().isNotEmpty &&
        ch.codeUnitAt(0) >= 0x20) {
      _startEdit(ch);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  /// Handles a key that reaches the grid while a cell is being edited, because
  /// the editor has not taken the focus yet (a second key within one frame).
  /// The editor's own keys act as they do in the editor, and a character is
  /// kept.
  KeyEventResult _onKeyWhileEditing(KeyEvent event) {
    if (!focusNode.hasPrimaryFocus) return KeyEventResult.ignored;
    final handled = _onEditorKey(focusNode, event);
    if (handled == KeyEventResult.handled) return handled;
    final ch = event.character;
    final keyboard = HardwareKeyboard.instance;
    if (ch == null ||
        ch.trim().isEmpty ||
        ch.codeUnitAt(0) < 0x20 ||
        keyboard.isControlPressed ||
        keyboard.isAltPressed) {
      return KeyEventResult.ignored;
    }
    final v = _editController.value;
    final start = v.selection.isValid ? v.selection.start : v.text.length;
    final end = v.selection.isValid ? v.selection.end : v.text.length;
    _editController.value = TextEditingValue(
      text: v.text.replaceRange(start, end, ch),
      selection: TextSelection.collapsed(offset: start + ch.length),
    );
    _editFocus.requestFocus();
    return KeyEventResult.handled;
  }

  KeyEventResult _onEditorKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    // On the web a character typed while the browser moves its text input to
    // the editor arrives without its text, so it is typed here (otherwise «тн»
    // typed immediately after Shift+→ would keep only «т»; `keepTypedKey`, as
    // `TableSectionGrid`). Not for the grid's own node, where
    // [_onKeyWhileEditing] types it.
    if (node != focusNode && (node == _editFocus || _editFocus.hasFocus)) {
      keepTypedKey(
        event,
        controller: _editController,
        typing: () => mounted && _editing && _editFocus.hasFocus,
      );
    }
    final key = event.logicalKey;
    final keyboard = HardwareKeyboard.instance;
    if (key == LogicalKeyboardKey.escape) {
      _cancelEdit();
      return KeyEventResult.handled;
    }
    final enter =
        key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter;
    if (keyboard.isControlPressed || keyboard.isMetaPressed) {
      // Ctrl+S / Ctrl+Enter / Ctrl+P (⌘ on a Mac): take the value, then the
      // form acts.
      if (AppCommands.primaryHeld &&
          (enter ||
              key == LogicalKeyboardKey.keyS ||
              key == LogicalKeyboardKey.keyP)) {
        return _commitEdit() ? KeyEventResult.ignored : KeyEventResult.handled;
      }
      return KeyEventResult.ignored;
    }
    final move = switch (key) {
      _ when enter => (0, 1),
      LogicalKeyboardKey.tab => (0, keyboard.isShiftPressed ? -1 : 1),
      LogicalKeyboardKey.arrowDown => (1, 0),
      LogicalKeyboardKey.arrowUp => (-1, 0),
      _ => null,
    };
    if (move == null) return KeyEventResult.ignored;
    _commitEdit(move: move);
    return KeyEventResult.handled;
  }

  /// A click on the header of the names ([by] `null`) or of the frozen
  /// column [by]: ascending, descending, as the rows came.
  void _toggleSort([int? by]) => setState(() {
    _range.clear(); // other rows at the positions of the range
    if (by != _sortBy) {
      _sortBy = by;
      _ascending = true;
      return;
    }
    _ascending = switch (_ascending) {
      null => true,
      true => false,
      false => null,
    };
  });

  // ---- copying --------------------------------------------------

  /// The range selected beyond the cursor (Shift+arrows, Shift+click, a
  /// drag of the mouse, «№», Ctrl+A) in the columns of the matrix: what
  /// Ctrl+C copies.
  final _range = TableSelectionModel();

  /// The selected range; `null` means only the cell under the cursor.
  TableSelection? get range => _range.value;

  TablePos get _cursor => (row: _row, col: _col);

  /// The number of columns in a copy: the row label (0), the columns of the row
  /// beside it, the columns of the matrix and the totals after them.
  int get _copyColumnCount =>
      1 + _leading.length + colKeys.length + _totals.length;

  /// The frozen column for copy column [c] after the label (a column of the row
  /// beside its name, or a total); `null` if [c] is a column of the matrix.
  _Frozen? _frozenOfCopy(int c) {
    final leading = _leading;
    if (c <= leading.length) return leading[c - 1];
    final at = c - 1 - leading.length - colKeys.length;
    return at >= 0 ? _totals[at] : null;
  }

  String _copyText(int p, int c) {
    final rows = rowKeys;
    if (p < 0 || p >= rows.length) return '';
    final r = rows[p];
    final cols = colKeys;
    if (c == 0) return r.label;
    if (_frozenOfCopy(c) case final t?) {
      return copyCellText(
        t.valueOf(r),
        kind: t.numeric ? CopyKind.number : CopyKind.text,
      );
    }
    {
      final col = cols[c - 1 - _leading.length];
      if (!_visible(r.value, col.value)) return '';
      return copyCellText(
        cells.textOf(r.value, col.value),
        kind: cells.numeric ? CopyKind.number : CopyKind.text,
      );
    }
  }

  String _copyHeader(int c) {
    if (c == 0) return cells.rowField.label;
    if (_frozenOfCopy(c) case final t?) return t.label;
    return colKeys[c - 1 - _leading.length].label;
  }

  /// Ctrl+C (Ctrl+Shift+C sets [headers]): copies the range of the matrix, or
  /// the cell under the cursor; whole rows include their labels and totals.
  Future<void> copySelection({bool headers = false}) async {
    final range = _range.rangeOr(_cursor, rowKeys.length, colKeys.length);
    if (range == null) return;
    final whole = _range.value?.wholeRows ?? false;
    await _copy(
      range.rows,
      whole
          ? _allCopyColumns
          : [for (final c in range.columns) c + 1 + _leading.length],
      headers: headers,
      wholeRows: whole,
    );
  }

  /// The columns of a whole row: its label, the cells, the totals.
  List<int> get _allCopyColumns => [
    for (var c = 0; c < _copyColumnCount; c++) c,
  ];

  /// «Копіювати рядок»: the row at [p] whole.
  Future<void> _copyRow(int p) => _copy([p], _allCopyColumns, wholeRows: true);

  /// «Копіювати таблицю»: copies every row whole, with the header line and the
  /// line under the rows («Разом»), as the matrix shows them; the selection and
  /// the cursor stay.
  Future<void> copyTable() async {
    final rows = rowKeys;
    if (rows.isEmpty) return;
    final cols = colKeys;
    final footer = _footers.firstOrNull;
    await _copy(
      [for (var p = 0; p < rows.length; p++) p],
      _allCopyColumns,
      headers: true,
      wholeRows: true,
      footer: footer == null
          ? null
          : [
              footer.label,
              for (final _ in _leading) '',
              for (final c in cols)
                copyCellText(footer.valueOf(c), kind: CopyKind.number),
              for (final _ in _totals) '',
            ],
    );
  }

  Future<void> _copy(
    List<int> rows,
    List<int> cols, {
    bool headers = false,
    bool wholeRows = false,
    List<String>? footer,
  }) => copyTableText(
    context,
    tableTsv(
      rows: rows,
      columns: cols,
      cell: _copyText,
      header: headers ? _copyHeader : null,
      footer: footer,
    ),
    rows: rows.length,
    columns: cols.length,
    wholeRows: wholeRows,
  );

  KeyEventResult? _selectionKey(FocusNode node, KeyEvent event) {
    final command = TableKeys.commandOf(event, context: context);
    if (command != null && node.hasPrimaryFocus) {
      switch (command) {
        case TableKeyCommand.copy:
          unawaited(copySelection());
        case TableKeyCommand.copyWithHeaders:
          unawaited(copySelection(headers: true));
        case TableKeyCommand.selectAll:
          setState(() => _range.all(rowKeys.length));
      }
      return KeyEventResult.handled;
    }
    if (TableKeys.isExtend(event)) {
      final at = _range.value?.extent ?? _cursor;
      final to = switch (event.logicalKey) {
        LogicalKeyboardKey.arrowDown => (row: at.row + 1, col: at.col),
        LogicalKeyboardKey.arrowUp => (row: at.row - 1, col: at.col),
        LogicalKeyboardKey.arrowLeft => (row: at.row, col: at.col - 1),
        LogicalKeyboardKey.arrowRight => (row: at.row, col: at.col + 1),
        LogicalKeyboardKey.home => (row: at.row, col: 0),
        LogicalKeyboardKey.end => (row: at.row, col: colKeys.length - 1),
        LogicalKeyboardKey.pageDown => (row: at.row + _pageRows, col: at.col),
        _ => (row: at.row - _pageRows, col: at.col),
      };
      final cell = (
        row: to.row.clamp(0, rowKeys.length - 1),
        col: to.col.clamp(0, colKeys.length - 1),
      );
      setState(() => _range.extend(_cursor, cell));
      return KeyEventResult.handled;
    }
    if (TableKeys.isMove(event) && _range.clear()) setState(() {});
    return null;
  }

  /// A mouse press on cell [row] × [col]. With Shift it extends the range to
  /// the cell and returns `true`, leaving the cursor where it is. Without Shift
  /// the old range is dropped, a drag may start, and it returns `false` so the
  /// cell becomes current.
  bool _rangePress(PointerDownEvent event, int row, int col) {
    if (!TableKeys.isMousePress(event)) return false;
    if (TableKeys.shift) {
      setState(() => _range.extend(_cursor, (row: row, col: col)));
      return true;
    }
    _range.startDrag((row: row, col: col));
    return false;
  }

  /// A mouse press on «№» of the row at [p] selects the whole row (its label,
  /// the cells, the totals); with Shift, the rows from the anchor to it.
  Widget _rowNumberPress(int p, Widget child, {Key? key}) => Listener(
    key: key,
    behavior: HitTestBehavior.translucent,
    onPointerDown: (event) {
      if (!TableKeys.isMousePress(event)) return;
      if (_editing && !_commitEdit()) return;
      final shift = TableKeys.shift;
      focusNode.requestFocus();
      setState(() => _range.rows(p, extend: shift, cursorRow: _row));
      if (!shift) select(p, _col);
    },
    child: child,
  );

  /// The copy menu on cell [row] × [col], opened by the right button or a long
  /// press of a finger.
  void _copyMenu(int row, int col, Offset position) {
    if (!_range.contains(row, col, colKeys.length)) {
      _range.clear();
      select(row, col);
    }
    focusNode.requestFocus();
    unawaited(
      showEntryMenu(
        context,
        position: position,
        entries: tableCopyEntries(
          context,
          TableCopyActions(
            copy: () => unawaited(copySelection()),
            copyWithHeaders: () => unawaited(copySelection(headers: true)),
            copyRow: () => unawaited(_copyRow(row)),
            copyTable: () => unawaited(copyTable()),
          ),
        ),
      ),
    );
  }

  // ---- build --------------------------------------------------------------

  /// The height last given to [MatrixGrid.onChromeHeight].
  double? _chromeHeight;

  /// After a layout: the height besides the rows, when it changed.
  void _reportChrome(Duration _) {
    final report = widget.onChromeHeight;
    if (report == null || !mounted || !_vScroll.hasClients) return;
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.hasSize) return;
    final chrome = box.size.height - _vScroll.position.viewportDimension;
    final last = _chromeHeight;
    if (last != null && (last - chrome).abs() < 0.5) return;
    _chromeHeight = chrome;
    report(chrome);
  }

  @override
  Widget build(BuildContext context) {
    _watchCodes();
    if (widget.onChromeHeight != null) {
      WidgetsBinding.instance.addPostFrameCallback(_reportChrome);
    }
    final style = GridStyle.of(context);
    final rows = rowKeys;
    final cols = colKeys;
    // A range over different rows or columns (another month) is dropped,
    // because a typed value goes into every cell of the range.
    _range.draw(
      rowCount: rows.length,
      rowAt: (r) => rows[r].value,
      columns: [for (final c in cols) c.value],
    );
    final leading = _leading;
    final totals = _totals;
    final footers = _footers;
    return Semantics(
      identifier: 'table:${widget.table.name}',
      container: true,
      child: Focus(
        focusNode: focusNode,
        autofocus: widget.autofocus,
        onKeyEvent: _onKey,
        child: ListenableBuilder(
          listenable: focusNode,
          builder: (context, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _editLine(context),
              Expanded(
                child: LayoutBuilder(
                  builder: (context, constraints) {
                    // The totals and the cells as wide as their widest value: a
                    // sum is never cut.
                    double widthOf(_Frozen t) => math.max(
                      _totalWidth,
                      math.max(
                        GridStyle.cellWidth(context, [
                          for (final r in rows) t.valueOf(r),
                        ], numeric: t.numeric),
                        GridStyle.labelWidth(context, t.label),
                      ),
                    );
                    _leadingWidths = [for (final t in leading) widthOf(t)];
                    _totalWidths = [for (final t in totals) widthOf(t)];
                    final left =
                        DsGrid.rowNumberWidth +
                        _labelWidth +
                        _leadingWidths.fold<double>(0, (a, b) => a + b);
                    final totalsWidth = _totalWidths.fold<double>(
                      0,
                      (a, b) => a + b,
                    );
                    _totalsScroll =
                        totals.isNotEmpty &&
                        constraints.maxWidth - left - totalsWidth <
                            _columnsInSight * _minColWidth;
                    final right = _totalsScroll ? 0.0 : totalsWidth;
                    final middle = math.max(
                      0.0,
                      constraints.maxWidth - left - right,
                    );
                    final n = math.max(1, cols.length);
                    _colWidth = math.max(
                      math.max(_minColWidth, _valuesWidth(context, rows, cols)),
                      middle / n,
                    );
                    _colsViewport = middle;
                    final totalWidths = _totalsScroll
                        ? const <double>[]
                        : _totalWidths;
                    _edges = GridStyle.columnEdges([
                      DsGrid.rowNumberWidth,
                      _labelWidth,
                      ..._leadingWidths,
                      middle,
                      ...totalWidths,
                    ]);
                    _footerEdges = GridStyle.columnEdges([
                      left,
                      middle,
                      ...totalWidths,
                    ]);
                    final colsWidth =
                        _colWidth * cols.length +
                        (_totalsScroll ? totalsWidth : 0);
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        _header(
                          context,
                          style,
                          cols,
                          leading,
                          totals,
                          colsWidth,
                        ),
                        Expanded(
                          child: _body(
                            context,
                            style,
                            rows,
                            cols,
                            leading,
                            totals,
                            colsWidth,
                          ),
                        ),
                        for (final (i, f) in footers.indexed)
                          _footerLine(
                            style,
                            left,
                            cols,
                            totals,
                            f,
                            colsWidth,
                            first: i == 0,
                          ),
                        if (colsWidth > middle + 0.5)
                          _scrollbar(left, right, middle, colsWidth),
                      ],
                    );
                  },
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// The line above the grid: the current cell with its fields, or the
  /// editor of what is typed.
  Widget _editLine(BuildContext context) {
    final r = currentRow;
    final c = currentCol;
    final scheme = Theme.of(context).colorScheme;
    final where = r == null || c == null
        ? ''
        : '${r.label}, ${c.tooltip ?? c.label}';
    final described = r == null || c == null || !_visible(r.value, c.value)
        ? ''
        : cells.describe(r.value, c.value);
    final error = r == null || c == null
        ? null
        : _cellErrors[(r.value, c.value)];
    final typed = cells.typedFields.map((f) => f.label).join(' ');
    // The keys are the keyboard's: a finger edits a cell with a tap.
    final hint = [
      'Наберіть: $typed${cells.shape.multiple ? ' / …' : ''}',
      if (cells.shape.details.isNotEmpty || cells.shape.multiple)
        AppCommands.byInput(
          context,
          keys: 'Enter — усі поля клітинки',
          touch: '',
        ),
      if (_canAddRows)
        AppCommands.byInput(
          context,
          keys: '${AppCommands.createKey} — додати рядок',
          touch: '',
        ),
    ].where((part) => part.isNotEmpty).join('; ');
    return Container(
      key: const Key('matrix-edit-line'),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: scheme.outlineVariant)),
      ),
      padding: DsPage.toolbar,
      child: SizedBox(
        // A low window keeps its height for the rows.
        height: CompactWindow.lowOf(context)
            ? DsSize.compactButton
            : DsSize.control,
        child: Row(
          children: [
            Flexible(
              flex: 2,
              child: OverflowText(where, style: DsText.strong(context)),
            ),
            const SizedBox(width: DsSpace.md),
            Expanded(
              flex: 3,
              child: _editing
                  ? GridCellEditor(
                      fieldKey: const Key('matrix-cell-input'),
                      controller: _editController,
                      focusNode: _editFocus,
                      onKey: _onEditorKey,
                      inCell: false,
                      // The on-screen keyboard: digits for a single number, and
                      // its «Готово» accepts the value as Enter does.
                      keyboardType: _numberOnly
                          ? const TextInputType.numberWithOptions(decimal: true)
                          : null,
                      textInputAction: TextInputAction.done,
                      onSubmitted: (_) {
                        if (_editing) _commitEdit(move: (0, 1));
                      },
                      hint: cells.valueField.hint ?? typed,
                    )
                  : OverflowText(
                      described.isEmpty
                          ? (widget.readOnly ? 'Порожньо' : 'Порожньо. $hint')
                          : described,
                      key: const Key('matrix-cell-description'),
                      style: DsText.muted(context),
                    ),
            ),
            // The codes that fit what is typed (the value a closed list).
            if (_editing && error == null && cells.closed) ...[
              const SizedBox(width: DsSpace.md),
              Flexible(
                flex: 3,
                child: ValueListenableBuilder<TextEditingValue>(
                  valueListenable: _editController,
                  builder: (context, typed, _) => OverflowText(
                    [
                      for (final e in cells.matching(typed.text).take(8))
                        '${e.value} — ${e.label}',
                    ].join(', '),
                    key: const Key('matrix-cell-suggestions'),
                    style: DsText.muted(context),
                  ),
                ),
              ),
            ],
            if (error != null) ...[
              const SizedBox(width: DsSpace.md),
              Flexible(
                flex: 3,
                child: OverflowText(
                  error.replaceAll('\n', '; '),
                  key: const Key('matrix-cell-error'),
                  style: DsText.body(context).copyWith(color: scheme.error),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  /// The header of the frozen column [i] (of [_leading] then [_totals]):
  /// a click sorts the rows by it.
  Widget _frozenHeader(_Frozen t, int i, double width) => SizedBox(
    width: width,
    child: MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        key: Key('matrix-sort-$i'),
        behavior: HitTestBehavior.opaque,
        onTap: () => _toggleSort(i),
        child: GridHeaderLabel(
          t.label,
          numeric: t.numeric,
          maxLines: DsGrid.headerMaxLines,
          ascending: _sortBy == i ? _ascending : null,
        ),
      ),
    ),
  );

  Widget _header(
    BuildContext context,
    GridStyle style,
    List<MatrixKey> cols,
    List<_Frozen> leading,
    List<_Frozen> totals,
    double colsWidth,
  ) {
    final scheme = Theme.of(context).colorScheme;
    final captions = cols.any((c) => c.caption != null);
    // A low window keeps its height for the rows: «1 пн» in one line.
    final inLine = captions && CompactWindow.lowOf(context);
    // A total with a long name («Вечірніх годин») still takes its two lines.
    final names = GridStyle.headerLines(
      context,
      [for (final t in leading) t.label, for (final t in totals) t.label],
      [
        for (var i = 0; i < leading.length; i++) _leadingWidthOf(i),
        for (var i = 0; i < totals.length; i++) _totalWidthOf(i),
      ],
    );
    return Container(
      key: const Key('matrix-header'),
      height: GridStyle.headerHeightOf(
        context,
        math.max(captions && !inLine ? 2 : 1, names),
      ),
      decoration: style.headerDecoration,
      foregroundDecoration: style.headerForeground(columns: _edges),
      child: Row(
        children: [
          const SizedBox(
            width: DsGrid.rowNumberWidth,
            child: Center(child: GridHeaderLabel('№', centered: true)),
          ),
          SizedBox(
            width: _labelWidth,
            child: MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                key: const Key('matrix-rows-header'),
                behavior: HitTestBehavior.opaque,
                onTap: _toggleSort,
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: GridHeaderLabel(
                    cells.rowField.label,
                    ascending: _sortBy == null ? _ascending : null,
                  ),
                ),
              ),
            ),
          ),
          for (var i = 0; i < leading.length; i++)
            _frozenHeader(leading[i], i, _leadingWidthOf(i)),
          Expanded(
            child: _shifted(
              colsWidth,
              Row(
                children: [
                  for (final c in cols)
                    SizedBox(
                      width: _colWidth,
                      // The tooltip appears only when it says more than the
                      // header, or when the header is cut and the tooltip gives
                      // it in full. No tooltip just repeats the header.
                      child: Flex(
                        direction: inLine ? Axis.horizontal : Axis.vertical,
                        mainAxisAlignment: MainAxisAlignment.center,
                        spacing: inLine ? DsSpace.xxs : 0,
                        children: [
                          Flexible(
                            flex: inLine ? 1 : 0,
                            child: OverflowText(
                              c.label,
                              tooltip: c.tooltip,
                              style: style.headerText().copyWith(
                                color: c.muted ? scheme.error : null,
                              ),
                            ),
                          ),
                          if (c.caption case final cap?)
                            Text(cap, style: DsText.captionMuted(context)),
                        ],
                      ),
                    ),
                  if (_totalsScroll)
                    for (var i = 0; i < totals.length; i++)
                      _frozenHeader(
                        totals[i],
                        leading.length + i,
                        _totalWidthOf(i),
                      ),
                ],
              ),
            ),
          ),
          if (!_totalsScroll)
            for (var i = 0; i < totals.length; i++)
              _frozenHeader(totals[i], leading.length + i, _totalWidthOf(i)),
        ],
      ),
    );
  }

  /// The columns part of a line: [child] of [colsWidth] shifted by the
  /// horizontal scroll and clipped to the room between the frozen parts.
  Widget _shifted(double colsWidth, Widget child) => ClipRect(
    child: OverflowBox(
      alignment: Alignment.centerLeft,
      minWidth: colsWidth,
      maxWidth: colsWidth,
      child: Transform.translate(offset: Offset(-_hOffset, 0), child: child),
    ),
  );

  Widget _body(
    BuildContext context,
    GridStyle style,
    List<MatrixKey> rows,
    List<MatrixKey> cols,
    List<_Frozen> leading,
    List<_Frozen> totals,
    double colsWidth,
  ) {
    if (rows.isEmpty) {
      return EmptyState(
        message: _canAddRows
            ? AppCommands.byInput(
                context,
                keys:
                    'Рядків немає. ${AppCommands.createKey} — додати «${cells.rowField.label}»',
                touch: 'Рядків немає',
              )
            : 'Рядків немає',
        dense: true,
      );
    }
    final focused = focusNode.hasFocus || _editFocus.hasFocus;
    final text = style.cellText();
    final numeric = style.cellText(numeric: true);
    return Scrollbar(
      controller: _vScroll,
      child: ListView.builder(
        controller: _vScroll,
        itemExtent: DsGridSize.of(context).row,
        itemCount: rows.length,
        itemBuilder: (context, p) {
          final r = rows[p];
          final selected = p == _row;
          List<Widget> totalCells() => [
            for (var i = 0; i < totals.length; i++)
              _textCell(
                totals[i].valueOf(r),
                totals[i].numeric ? numeric : text,
                width: _totalWidthOf(i),
                numeric: totals[i].numeric,
              ),
          ];
          return Container(
            key: ValueKey('matrix-row-${r.value}'),
            decoration: style.rowBackground(
              color: style.rowColor(selected: selected, focused: focused),
              columns: _edges,
            ),
            foregroundDecoration: style.rowForeground(
              selected: selected,
              focused: focused,
            ),
            child: Row(
              children: [
                _rowNumberPress(
                  p,
                  key: ValueKey('matrix-number-${r.value}'),
                  SizedBox(
                    width: DsGrid.rowNumberWidth,
                    child: Center(
                      child: Text('${p + 1}', style: style.rowNumberText),
                    ),
                  ),
                ),
                SizedBox(
                  width: _labelWidth,
                  child: Padding(
                    padding: DsGrid.cellPadding,
                    child: OverflowText(
                      r.label,
                      style: text,
                      tooltip: r.tooltip,
                    ),
                  ),
                ),
                for (var i = 0; i < leading.length; i++)
                  _textCell(
                    leading[i].valueOf(r),
                    leading[i].numeric ? numeric : text,
                    width: _leadingWidthOf(i),
                    numeric: leading[i].numeric,
                  ),
                Expanded(
                  child: _shifted(
                    colsWidth,
                    Row(
                      children: [
                        for (var c = 0; c < cols.length; c++)
                          _cell(
                            context,
                            r,
                            cols[c],
                            p,
                            c,
                            cursor: selected && c == _col,
                            focused: focused,
                            style: style,
                            text: cells.numeric ? numeric : text,
                          ),
                        if (_totalsScroll) ...totalCells(),
                      ],
                    ),
                  ),
                ),
                if (!_totalsScroll) ...totalCells(),
              ],
            ),
          );
        },
      ),
    );
  }

  /// The width of the column of total [i] from the last layout.
  double _totalWidthOf(int i) =>
      i < _totalWidths.length ? _totalWidths[i] : _totalWidth;

  /// The width of column [i] of a row beside its name, from the last layout.
  double _leadingWidthOf(int i) =>
      i < _leadingWidths.length ? _leadingWidths[i] : _totalWidth;

  Widget _textCell(
    String value,
    TextStyle style, {
    required double width,
    bool numeric = false,
  }) => SizedBox(
    width: width,
    child: Padding(
      padding: DsGrid.cellPadding,
      child: Align(
        alignment: numeric ? Alignment.centerRight : Alignment.centerLeft,
        child: OverflowText(value, style: style),
      ),
    ),
  );

  Widget _cell(
    BuildContext context,
    MatrixKey r,
    MatrixKey c,
    int row,
    int col, {
    required bool cursor,
    required bool focused,
    required GridStyle style,
    required TextStyle text,
  }) {
    final scheme = Theme.of(context).colorScheme;
    final label = cursor && _editing
        ? _editController.text
        : (_visible(r.value, c.value) ? cells.textOf(r.value, c.value) : '');
    final error = _cellErrors[(r.value, c.value)];
    final shown = !(cursor && _editing) && _visible(r.value, c.value);
    final tone = shown ? cells.toneOf(r.value, c.value) : null;
    final bold = shown && cells.emphasized(r.value, c.value);
    final box = Container(
      width: _colWidth,
      decoration: BoxDecoration(
        color: c.muted && !cursor ? scheme.surfaceContainerHigh : null,
        // The cell marks the cursor and the error as a cell of a
        // `TableSectionGrid` does.
        border: (cursor && focused) || error != null
            ? style.cellBorder(cursor: cursor && focused, error: error != null)
            : Border(left: style.divider),
      ),
      alignment: Alignment.center,
      padding: const EdgeInsets.symmetric(horizontal: DsSpace.xxs),
      child: Text(
        label,
        maxLines: 1,
        overflow: TextOverflow.clip,
        softWrap: false,
        style: text.copyWith(
          color: tone == null ? null : scheme.toneColor(_statusTone(tone)),
          fontWeight: bold ? DsFontWeight.strong : null,
        ),
      ),
    );
    return Listener(
      key: ValueKey('matrix-cell-${r.value}-${c.value}'),
      behavior: HitTestBehavior.opaque,
      onPointerDown: (event) {
        if (_editing && !_commitEdit()) return;
        focusNode.requestFocus();
        if (_rangePress(event, row, col)) return;
        select(row, col);
      },
      onPointerUp: (_) => _range.endDrag(),
      onPointerCancel: (_) => _range.endDrag(),
      // A finger edits with one tap, as in a cell of a table part; the mouse
      // edits with a double click, Enter or F2.
      child: FingerTap(
        onTap: () => unawaited(_openCell()),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          // No «tap» in the semantics tree: the web with the semantics on
          // turns a click on a node with one into that action and drops
          // the press the `Listener` above selects by.
          excludeFromSemantics: true,
          onDoubleTap: () => unawaited(_openCell()),
          // The menu at the press of the right button.
          child: MenuClick(
            behavior: HitTestBehavior.opaque,
            onMenu: (at) => _copyMenu(row, col, at),
            // A long press of a finger opens the same menu; a held mouse button
            // is still a click.
            child: FingerLongPress(
              onLongPressStart: (d) => _copyMenu(row, col, d.globalPosition),
              child: TableRangeMark(
                selected: _range.contains(row, col, colKeys.length),
                focused: focused,
                onDragOver: () {
                  if (_range.dragTo((row: row, col: col))) setState(() {});
                },
                child: error == null
                    ? box
                    : Tooltip(message: error, child: box),
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// A line under the rows: the values of [footer] by column, with nothing
  /// under the totals of the rows.
  Widget _footerLine(
    GridStyle style,
    double left,
    List<MatrixKey> cols,
    List<_Frozen> totals,
    _Footer footer,
    double colsWidth, {
    required bool first,
  }) {
    List<Widget> totalCells() => [
      for (var i = 0; i < totals.length; i++)
        _textCell(
          '',
          style.totalText,
          width: _totalWidthOf(i),
          numeric: totals[i].numeric,
        ),
    ];
    return Container(
      key: first
          ? const Key('matrix-footer')
          : Key('matrix-footer-${footer.label}'),
      height: DsGridSize.of(context).footer,
      decoration: style.footerDecoration,
      foregroundDecoration: style.footerForeground(columns: _footerEdges),
      child: DefaultTextStyle.merge(
        style: style.totalText,
        child: Row(
          children: [
            SizedBox(
              width: left,
              child: Padding(
                padding: DsGrid.cellPadding,
                child: OverflowText(footer.label),
              ),
            ),
            Expanded(
              child: _shifted(
                colsWidth,
                Row(
                  children: [
                    for (final c in cols)
                      SizedBox(
                        width: _colWidth,
                        child: Center(
                          child: Text(
                            footer.valueOf(c),
                            maxLines: 1,
                            overflow: TextOverflow.clip,
                            softWrap: false,
                          ),
                        ),
                      ),
                    if (_totalsScroll) ...totalCells(),
                  ],
                ),
              ),
            ),
            if (!_totalsScroll) ...totalCells(),
          ],
        ),
      ),
    );
  }

  /// Horizontal scrolling of the columns for the mouse; the keyboard scrolls
  /// them by moving the cursor.
  Widget _scrollbar(double left, double right, double middle, double width) =>
      Row(
        children: [
          SizedBox(width: left),
          SizedBox(
            width: middle,
            child: Scrollbar(
              controller: _hScroll,
              thumbVisibility: true,
              child: SingleChildScrollView(
                key: const Key('matrix-hscroll'),
                controller: _hScroll,
                scrollDirection: Axis.horizontal,
                child: SizedBox(width: width, height: DsSpace.md),
              ),
            ),
          ),
          SizedBox(width: right),
        ],
      );
}
