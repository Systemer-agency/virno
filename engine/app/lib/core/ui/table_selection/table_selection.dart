/// Spreadsheet-style table copying: one selection model and one «to TSV»
/// function for every grid: `DenseTable` (lists), `TableSectionGrid` (table
/// parts), `ReportTable` (reports) and `MatrixGrid` (a table part as a matrix).
///
/// A grid keeps its own cursor (the current cell). The selection is what is
/// selected beyond it: a rectangle from an anchor to an extent (Shift+arrows,
/// Shift+click, a mouse drag), or whole rows (a click on «№», Ctrl+A). Without
/// a selection Ctrl+C copies the cell under the cursor.
///
/// Rows and columns are on-screen positions: the order of a sorted list or
/// report, and the columns as drawn.
library;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../format/decimal.dart';
import '../../format/plural.dart';
import '../actions/action_host/action_host.dart';
import '../actions/action_menu/action_menu.dart';
import '../actions/app_commands.dart';
import '../ds/ds.dart';

/// A cell of a grid: its row and column positions on the screen.
typedef TablePos = ({int row, int col});

/// A rectangle of cells, the edges inclusive.
@immutable
class TableRange {
  const TableRange({
    required this.top,
    required this.left,
    required this.bottom,
    required this.right,
  });

  /// The one cell [cell].
  TableRange.cell(TablePos cell)
    : top = cell.row,
      bottom = cell.row,
      left = cell.col,
      right = cell.col;

  final int top;
  final int left;
  final int bottom;
  final int right;

  int get rowCount => bottom - top + 1;
  int get columnCount => right - left + 1;

  /// The row positions, top to bottom.
  List<int> get rows => [for (var r = top; r <= bottom; r++) r];

  /// The column positions, left to right.
  List<int> get columns => [for (var c = left; c <= right; c++) c];

  bool contains(int row, int col) =>
      row >= top && row <= bottom && col >= left && col <= right;

  @override
  bool operator ==(Object other) =>
      other is TableRange &&
      other.top == top &&
      other.left == left &&
      other.bottom == bottom &&
      other.right == right;

  @override
  int get hashCode => Object.hash(top, left, bottom, right);

  @override
  String toString() => 'TableRange($top,$left–$bottom,$right)';
}

/// What is selected in a grid beyond its cursor: the cells from [anchor] to
/// [extent], or, with [wholeRows], every column of the rows between them.
@immutable
class TableSelection {
  const TableSelection({
    required this.anchor,
    required this.extent,
    this.wholeRows = false,
  });

  /// The rows [from] … [to] whole (a click of «№», Shift+click of «№»).
  const TableSelection.rows(int from, int to)
    : anchor = (row: from, col: 0),
      extent = (row: to, col: 0),
      wholeRows = true;

  /// Every row of a grid of [rowCount] rows (Ctrl+A).
  const TableSelection.all(int rowCount)
    : anchor = (row: 0, col: 0),
      extent = (row: rowCount - 1, col: 0),
      wholeRows = true;

  /// Where the selection started: the cursor before Shift+arrows, the cell
  /// a drag started on.
  final TablePos anchor;

  /// The current end of the selection.
  final TablePos extent;

  /// Whether every column of the rows is selected, regardless of the columns of
  /// [anchor] and [extent].
  final bool wholeRows;

  /// The selection that runs from the same anchor to [cell].
  TableSelection extendTo(TablePos cell) =>
      TableSelection(anchor: anchor, extent: cell, wholeRows: wholeRows);

  /// The rectangle in a grid of [columnCount] columns.
  TableRange range(int columnCount) {
    final top = anchor.row < extent.row ? anchor.row : extent.row;
    final bottom = anchor.row < extent.row ? extent.row : anchor.row;
    if (wholeRows) {
      return TableRange(
        top: top,
        left: 0,
        bottom: bottom,
        right: columnCount - 1,
      );
    }
    return TableRange(
      top: top,
      left: anchor.col < extent.col ? anchor.col : extent.col,
      bottom: bottom,
      right: anchor.col < extent.col ? extent.col : anchor.col,
    );
  }

  /// Whether the selection holds more than its anchor cell: a lone cell is just
  /// the cursor, not a selection.
  bool get isRange => wholeRows || anchor != extent;

  /// The selection inside a grid of [rowCount] × [columnCount]: its cells
  /// clamped to the grid; `null` for an empty grid.
  TableSelection? fit(int rowCount, int columnCount) {
    if (rowCount <= 0 || columnCount <= 0) return null;
    TablePos clamp(TablePos c) => (
      row: c.row.clamp(0, rowCount - 1),
      col: c.col.clamp(0, columnCount - 1),
    );
    return TableSelection(
      anchor: clamp(anchor),
      extent: clamp(extent),
      wholeRows: wholeRows,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is TableSelection &&
      other.anchor == anchor &&
      other.extent == extent &&
      other.wholeRows == wholeRows;

  @override
  int get hashCode => Object.hash(anchor, extent, wholeRows);

  @override
  String toString() =>
      'TableSelection($anchor → $extent${wholeRows ? ', rows' : ''})';
}

/// The selection a grid holds and changes: keys, presses and mouse drags change
/// it the same way in every grid. The grid moves its cursor itself and tells
/// this model where the cursor went and, on every build, what it draws
/// ([draw]).
class TableSelectionModel {
  TableSelection? _value;

  /// What the grid has drawn last ([draw]): the selection was made on it.
  ({int rowCount, Object? Function(int row) rowAt, List<Object?> columns})?
  _drawn;

  /// Records that the grid now draws [rowCount] rows and [columns]; [rowAt]
  /// names the row at a screen position, and [same] says whether two of these
  /// names are one row (equality if omitted). Called on every build, before the
  /// selection is read.
  ///
  /// The selection consists of screen positions, so it survives only while each
  /// of its rows is still the row it was made on. Different rows (a filter,
  /// another period, a server-side order, a collapsed group, a moved row) clear
  /// it, however many rows arrived; otherwise Ctrl+C would copy rows nobody
  /// selected. Rows outside the selection may change. «Усе» (Ctrl+A) is cleared
  /// when the table grows or shrinks, since it is no longer all of it.
  ///
  /// [rowAt] is also called later, for the rows of this build, so it must read
  /// what it closes over, not the state of the grid.
  void draw({
    required int rowCount,
    required Object? Function(int row) rowAt,
    required List<Object?> columns,
    bool Function(Object? a, Object? b)? same,
  }) {
    final was = _drawn;
    _drawn = (rowCount: rowCount, rowAt: rowAt, columns: columns);
    final start = _drag;
    final held =
        _value ??
        (start == null ? null : TableSelection(anchor: start, extent: start));
    if (was == null || held == null) return;
    final cells = held.range(columns.length);
    final whole = cells.top == 0 && cells.bottom == was.rowCount - 1;
    bool kept(int r) {
      final before = was.rowAt(r);
      final now = rowAt(r);
      return same == null ? before == now : same(before, now);
    }

    final stands =
        cells.bottom < rowCount &&
        cells.bottom < was.rowCount &&
        !(held.wholeRows && whole && rowCount != was.rowCount) &&
        listEquals(was.columns, columns) &&
        cells.rows.every(kept);
    if (stands) return;
    _value = null;
    _drag = null;
  }

  /// The cell a mouse drag started on; `null` if there is no drag.
  TablePos? _drag;

  /// What is selected now; `null` if only the cell under the cursor.
  TableSelection? get value => _value;

  /// Whether more than the cell under the cursor is selected.
  bool get hasRange => _value?.isRange ?? false;

  /// Whether a drag of the mouse is under way.
  bool get dragging => _drag != null;

  /// Drops the selection: a move of the cursor without Shift, a plain
  /// click, a new order.
  bool clear() {
    final had = _value != null;
    _value = null;
    return had;
  }

  /// Shift+arrows, Shift+click: the selection from where it started (from
  /// [from], the cursor before the move, when there was none) to [to].
  void extend(TablePos from, TablePos to) {
    final next = (_value ?? TableSelection(anchor: from, extent: from))
        .extendTo(to);
    _value = next.isRange ? next : null;
  }

  /// A press of the primary mouse button on [cell] without Shift: the old
  /// selection is cleared, and a drag may start here.
  void startDrag(TablePos cell) {
    _value = null;
    _drag = cell;
  }

  /// The mouse, with the button held, has entered [cell]: selects the rectangle
  /// from the pressed cell to it. Returns `false` if no drag is under way.
  bool dragTo(TablePos cell) {
    final from = _drag;
    if (from == null) return false;
    final next = TableSelection(anchor: from, extent: cell);
    _value = next.isRange ? next : null;
    return true;
  }

  /// The button of the mouse is up.
  void endDrag() => _drag = null;

  /// A click on «№» of row [row] selects the whole row; with [extend] (Shift),
  /// the rows from the anchor of the selection (or from [cursorRow]) to it.
  void rows(int row, {bool extend = false, int? cursorRow}) {
    final from = extend ? (_value?.anchor.row ?? cursorRow ?? row) : row;
    _value = TableSelection.rows(from, row);
  }

  /// Ctrl+A: selects every row of a grid of [rowCount] rows.
  void all(int rowCount) {
    _value = rowCount <= 0 ? null : TableSelection.all(rowCount);
  }

  /// Whether the cell [row] × [col] is in the selection of a grid of
  /// [columnCount] columns.
  bool contains(int row, int col, int columnCount) {
    final v = _value;
    if (v == null || !v.isRange) return false;
    return v.range(columnCount).contains(row, col);
  }

  /// What Ctrl+C copies in a grid of [rowCount] × [columnCount]: the
  /// selection, or the cell [cursor] without one; `null` for an empty
  /// grid.
  TableRange? rangeOr(TablePos cursor, int rowCount, int columnCount) {
    if (rowCount <= 0 || columnCount <= 0) return null;
    final v = _value?.fit(rowCount, columnCount);
    if (v != null && v.isRange) return v.range(columnCount);
    return TableRange.cell((
      row: cursor.row.clamp(0, rowCount - 1),
      col: cursor.col.clamp(0, columnCount - 1),
    ));
  }
}

/// The selection or copy command a key pressed in a grid asks for.
enum TableKeyCommand {
  /// Ctrl+C, Ctrl+Ins: copy the selection (or the cell).
  copy,

  /// Ctrl+Shift+C: copy it with the header line.
  copyWithHeaders,

  /// Ctrl+A: select every row.
  selectAll,
}

/// The selection keys, for a grid that reads its keys itself.
abstract final class TableKeys {
  /// The command of [event] (a key down), or `null`. With [context] (the
  /// table's), a key the screen has given its own action (an `AppAction` with
  /// that shortcut in a host above, [ActionHost.takesKey]) belongs to the
  /// screen, so the result is `null`.
  static TableKeyCommand? commandOf(KeyEvent event, {BuildContext? context}) {
    if (event is! KeyDownEvent) return null;
    if (context != null && ActionHost.takesKey(context, event)) return null;
    final keyboard = HardwareKeyboard.instance;
    bool pressed(SingleActivator a) => a.accepts(event, keyboard);
    if (pressed(AppCommands.copyCells) || pressed(AppCommands.copyCellsIns)) {
      return TableKeyCommand.copy;
    }
    if (pressed(AppCommands.copyWithHeaders)) {
      return TableKeyCommand.copyWithHeaders;
    }
    if (pressed(AppCommands.selectAll)) return TableKeyCommand.selectAll;
    return null;
  }

  static final _moves = {
    LogicalKeyboardKey.arrowUp,
    LogicalKeyboardKey.arrowDown,
    LogicalKeyboardKey.arrowLeft,
    LogicalKeyboardKey.arrowRight,
    LogicalKeyboardKey.home,
    LogicalKeyboardKey.end,
    LogicalKeyboardKey.pageUp,
    LogicalKeyboardKey.pageDown,
  };

  /// Whether [event] moves the cursor: an arrow, Home, End, PgUp, PgDn.
  static bool isMove(KeyEvent event) => _moves.contains(event.logicalKey);

  /// Whether [event] is a move with Shift alone (no Ctrl, Alt, ⌘): it
  /// extends the selection.
  static bool isExtend(KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return false;
    final keyboard = HardwareKeyboard.instance;
    return isMove(event) &&
        keyboard.isShiftPressed &&
        !keyboard.isControlPressed &&
        !keyboard.isAltPressed &&
        !keyboard.isMetaPressed;
  }

  /// Whether the press [event] is of the primary button of a mouse (not a
  /// finger: a finger scrolls, its long press is the menu).
  static bool isMousePress(PointerDownEvent event) =>
      event.kind == PointerDeviceKind.mouse &&
      event.buttons == kPrimaryMouseButton;

  /// Whether Shift is held now (Shift+click).
  static bool get shift => HardwareKeyboard.instance.isShiftPressed;
}

/// The kind of a value for a spreadsheet, which decides how [copyCellText]
/// writes it.
enum CopyKind { text, number, date }

final _spaces = RegExp(r'[\s   ]');
final _plainNumber = RegExp(r'^-?\d+([.,]\d+)?$');
final _isoDate = RegExp(r'^(\d{4})-(\d{2})-(\d{2})(?:[T ].*)?$');

/// The text of a cell for a spreadsheet: what Excel or Google Таблиці with
/// Ukrainian settings read as a number or a date.
///
/// * [CopyKind.number]: the digits without thousands separators, with a decimal
///   comma («1 234,50» and `"1234.50"` both give «1234,50»); text that is not a
///   number («—», «3 шт.») stays as it is.
/// * [CopyKind.date]: `2026-03-15` gives «15.03.2026»; a date shown as
///   «15.03.2026» stays.
/// * [CopyKind.text]: as shown (a reference by its name).
///
/// This is the single rule of the client: the CSV of a report writes its
/// numbers and dates by it too.
String copyCellText(String shown, {CopyKind kind = CopyKind.text}) {
  switch (kind) {
    case CopyKind.text:
      return shown;
    case CopyKind.number:
      final bare = shown.replaceAll(_spaces, '');
      if (!_plainNumber.hasMatch(bare)) return shown;
      final d = Decimal.tryParse(bare.replaceAll(',', '.'));
      return d == null ? shown : d.format(groupSeparator: '');
    case CopyKind.date:
      final m = _isoDate.firstMatch(shown.trim());
      if (m == null) return shown;
      return '${m.group(3)}.${m.group(2)}.${m.group(1)}';
  }
}

/// A text that a spreadsheet would run as a formula on paste: it begins with
/// `=` or `@`, or with a sign before something that is not a number and calls
/// or refers (`+SUM(…)`, `-cmd|…`). An amount, a phone number and «- без
/// договору» are not.
bool _runs(String value) {
  final text = value.trimLeft();
  if (text.startsWith('=') || text.startsWith('@')) return true;
  return (text.startsWith('+') || text.startsWith('-')) &&
      _letter.hasMatch(text) &&
      _call.hasMatch(text);
}

final _letter = RegExp(r'\p{L}', unicode: true);
final _call = RegExp(r'[(|!]');

/// One field of a TSV line. Text with a tab, a line break or a quote is quoted
/// and its quotes doubled, as Excel writes and reads it. The text of a document
/// or a bank statement may come from anyone, so text that would run as a
/// formula gets a leading apostrophe, which marks it as text in a spreadsheet.
String _tsvField(String cell) {
  final value = _runs(cell) ? "'$cell" : cell;
  if (value.contains('\t') ||
      value.contains('\n') ||
      value.contains('\r') ||
      value.contains('"')) {
    return '"${value.replaceAll('"', '""')}"';
  }
  return value;
}

/// The [rows] × [columns] cells of a grid as TSV, which a spreadsheet pastes
/// cell by cell: tabs between cells, one line per row. [cell] gives the text of
/// a cell as [copyCellText] writes it; [header] gives the label of a column
/// and, when passed, makes the first line (Ctrl+Shift+C); [footer] is a last
/// line (the totals of a report copied whole).
String tableTsv({
  required List<int> rows,
  required List<int> columns,
  required String Function(int row, int column) cell,
  String Function(int column)? header,
  List<String>? footer,
}) {
  final lines = <String>[
    if (header != null)
      [for (final c in columns) _tsvField(header(c))].join('\t'),
    for (final r in rows)
      [for (final c in columns) _tsvField(cell(r, c))].join('\t'),
    if (footer != null) [for (final v in footer) _tsvField(v)].join('\t'),
  ];
  return lines.join('\n');
}

/// Puts [tsv] ([rows] × [columns] cells) on the clipboard and confirms it in a
/// short snack ([copiedMessage]): «Скопійовано значення», «Скопійовано: 3 рядки
/// × 4 колонки»; with [wholeRows], for rows with every column of the table (a
/// row, the whole table, «№», Ctrl+A): «Скопійовано 12 рядків».
Future<void> copyTableText(
  BuildContext context,
  String tsv, {
  required int rows,
  required int columns,
  bool wholeRows = false,
}) async {
  await Clipboard.setData(ClipboardData(text: tsv));
  if (!context.mounted) return;
  showSnack(
    context,
    copiedMessage(rows, columns, wholeRows: wholeRows),
    replace: true,
  );
}

/// The message of a copy of [rows] × [columns] cells; of [rows] whole
/// with [wholeRows] («Скопійовано N рядків», the line of headers not
/// counted).
String copiedMessage(int rows, int columns, {bool wholeRows = false}) {
  final lines = counted(rows, 'рядок', 'рядки', 'рядків');
  if (wholeRows) return 'Скопійовано $lines';
  if (rows == 1 && columns == 1) return 'Скопійовано значення';
  return 'Скопійовано: $lines × '
      '${counted(columns, 'колонка', 'колонки', 'колонок')}';
}

/// The actions behind the copy entries of a menu: copy the range (or the cell
/// under the cursor), the same with the header line, the row under the menu
/// with every column, and the whole table with its headers (what Ctrl+A and
/// Ctrl+Shift+C give, without touching the selection).
@immutable
class TableCopyActions {
  const TableCopyActions({
    required this.copy,
    required this.copyWithHeaders,
    required this.copyRow,
    required this.copyTable,
  });

  final VoidCallback copy;
  final VoidCallback copyWithHeaders;
  final VoidCallback copyRow;
  final VoidCallback copyTable;
}

/// Ids of the copy entries in the menu of a cell or a row.
abstract final class TableCopyIds {
  static const copy = 'table-copy';
  static const copyWithHeaders = 'table-copy-headers';
  static const copyRow = 'table-copy-row';
  static const copyTable = 'table-copy-table';
}

/// The labels of the copy entries and their keys for the mouse
/// ([AppCommands.withKey], [AppCommands.byInput]; a finger has no keys). Every
/// menu uses the same words: the popup of a list and a table part, the menu of
/// a report cell, «PDF ▾» and «⋮» of a report.
///
/// A popup menu (`showEntryMenu`, at most 280 px wide) shows the keys as a
/// smaller line under the label ([ActionMenuEntry.keys]), because a label with
/// its keys in brackets («Копіювати таблицю (Ctrl+A, Ctrl+Shift+C)») wraps in
/// the middle of the brackets. The menu of a report cell, a dialog wide enough,
/// keeps them in brackets ([copy], [copyWithHeaders], [copyTable]).
///
/// The label is «Копіювати в буфер», not «Копіювати»: the row menu of a journal
/// also has «Скопіювати» (F9, a new document with the same data), and the two
/// words differ by one letter.
abstract final class TableCopyLabels {
  static const copyLabel = 'Копіювати в буфер';
  static const copyWithHeadersLabel = 'Копіювати з заголовками';
  static const copyRow = 'Копіювати рядок';
  static const copyTableLabel = 'Копіювати таблицю';

  /// The keys of «Копіювати в буфер» for the mouse (Ctrl+C); `null` for a
  /// finger.
  static String? copyKeys(BuildContext context) =>
      _keys(context, AppCommands.hint(AppCommands.copyCells));

  /// The keys of «Копіювати з заголовками» (Ctrl+Shift+C).
  static String? copyWithHeadersKeys(BuildContext context) =>
      _keys(context, AppCommands.hint(AppCommands.copyWithHeaders));

  /// The keys of «Копіювати таблицю»: the two that do the same in a
  /// table, Ctrl+A, then Ctrl+Shift+C.
  static String? copyTableKeys(BuildContext context) => _keys(
    context,
    '${AppCommands.hint(AppCommands.selectAll)}, '
    '${AppCommands.hint(AppCommands.copyWithHeaders)}',
  );

  static String? _keys(BuildContext context, String keys) {
    final shown = AppCommands.byInput(context, keys: keys, touch: '');
    return shown.isEmpty ? null : shown;
  }

  static String _bracketed(String label, String? keys) =>
      keys == null ? label : '$label ($keys)';

  /// «Копіювати в буфер (Ctrl+C)», for a finger without the key.
  static String copy(BuildContext context) =>
      _bracketed(copyLabel, copyKeys(context));

  static String copyWithHeaders(BuildContext context) =>
      _bracketed(copyWithHeadersLabel, copyWithHeadersKeys(context));

  /// The icon of «Копіювати таблицю» in every menu.
  static const tableIcon = Icons.table_chart_outlined;

  /// «Копіювати таблицю (Ctrl+A, Ctrl+Shift+C)», for a finger without the
  /// keys.
  static String copyTable(BuildContext context) =>
      _bracketed(copyTableLabel, copyTableKeys(context));
}

/// The copy entries in the menu of a cell or a row (right button, a finger's
/// long press): «Копіювати в буфер», «Копіювати з заголовками», «Копіювати
/// рядок», «Копіювати таблицю», the same in every grid.
List<ActionMenuEntry> tableCopyEntries(
  BuildContext context,
  TableCopyActions actions, {
  bool dividerBefore = false,
}) => [
  ActionMenuEntry(
    id: TableCopyIds.copy,
    label: TableCopyLabels.copyLabel,
    keys: TableCopyLabels.copyKeys(context),
    icon: Icons.copy,
    onPressed: actions.copy,
    dividerBefore: dividerBefore,
  ),
  ActionMenuEntry(
    id: TableCopyIds.copyWithHeaders,
    label: TableCopyLabels.copyWithHeadersLabel,
    keys: TableCopyLabels.copyWithHeadersKeys(context),
    icon: Icons.table_rows_outlined,
    onPressed: actions.copyWithHeaders,
  ),
  ActionMenuEntry(
    id: TableCopyIds.copyRow,
    label: TableCopyLabels.copyRow,
    icon: Icons.content_copy_outlined,
    onPressed: actions.copyRow,
  ),
  ActionMenuEntry(
    id: TableCopyIds.copyTable,
    label: TableCopyLabels.copyTableLabel,
    keys: TableCopyLabels.copyTableKeys(context),
    icon: TableCopyLabels.tableIcon,
    onPressed: actions.copyTable,
  ),
];

/// A grid cell in a selected range: a translucent fill of the theme over it
/// ([GridStyle.rangeColor]), painted in front, so the cell keeps its colours
/// and the cursor frame under it. The box is there whether or not the cell is
/// selected, so the shape of the cell's subtree never changes with the
/// selection (a row that rebuilt its cells lost a double click in the middle).
///
/// [onDragOver] is called when the mouse enters the cell with the primary
/// button held: the grid extends a drag selection to it
/// (`TableSelectionModel.dragTo`).
class TableRangeMark extends StatelessWidget {
  const TableRangeMark({
    super.key,
    required this.selected,
    required this.child,
    this.focused = true,
    this.onDragOver,
  });

  final bool selected;

  /// Whether the grid has the keyboard: the fill is paler without it.
  final bool focused;
  final VoidCallback? onDragOver;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final grid = GridStyle.of(context);
    final drag = onDragOver;
    return MouseRegion(
      opaque: false,
      onEnter: drag == null
          ? null
          : (event) {
              if ((event.buttons & kPrimaryMouseButton) != 0) drag();
            },
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          color: selected ? grid.rangeColor(focused: focused) : null,
        ),
        child: child,
      ),
    );
  }
}

/// A table header ([child]) whose press takes the keyboard into the table
/// ([focus]), like a press on a row or a cell, so Ctrl+A, Ctrl+C, the arrows
/// and Enter work right after a sort. The focus is requested on press and again
/// on release: a text field that had the keyboard (the search over a list, a
/// report parameter) gives it up on a mouse press beside it (`onTapOutside`)
/// after the table has asked for it, which would leave nobody with the
/// keyboard.
Widget tableHeaderKeyboard({required FocusNode focus, required Widget child}) =>
    Listener(
      onPointerDown: (_) => focus.requestFocus(),
      onPointerUp: (_) => focus.requestFocus(),
      child: child,
    );
