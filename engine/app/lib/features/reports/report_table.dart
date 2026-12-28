import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/models/models.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/overflow_text/overflow_text.dart';
import '../../core/ui/input_mode/finger_long_press/finger_long_press.dart';
import '../../core/ui/input_mode/menu_click/menu_click.dart';
import '../../core/ui/input_mode/input_mode.dart';
import '../../core/ui/actions/action_menu/action_menu.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/table_selection/table_selection.dart';
import 'report_logic.dart';

/// The look of a [ReportCellStyle] in the grid.
GridCellLook gridLookOf(ReportCellStyle style) => switch (style) {
  ReportCellStyle.negative => GridCellLook.negative,
  ReportCellStyle.bold => GridCellLook.bold,
  ReportCellStyle.highlight => GridCellLook.highlight,
  ReportCellStyle.muted => GridCellLook.muted,
  ReportCellStyle.good => GridCellLook.good,
  ReportCellStyle.warning => GridCellLook.warning,
};

/// Text style of a cell formatted with [style] in the current theme
/// (`ReportRow.format` / `cellFormats`); `null` if none.
TextStyle? cellStyleText(BuildContext context, ReportCellStyle? style) =>
    style == null ? null : GridStyle.of(context).lookText(gridLookOf(style));

/// The number of key amount columns at the right end of a report: the last
/// group of a two-tier header («Сальдо на кінець»: Дт, Кт), the last columns of
/// a one-tier header whose labels name one group («Сальдо на кінець, Дт»,
/// «Сальдо на кінець, Кт»; [labelGroupOf]), or the last column, provided they
/// are all numeric; 0 otherwise. They stay in view while a table wider than its
/// space scrolls, because the balance or total is what is read first
/// (live-probe вада 11). It is derived from the column types and labels, never
/// from a report's code.
///
/// A pair is never split: otherwise the trial balance on a tablet in portrait
/// would keep only «Сальдо на кінець, Кт» in view, lying over «Сальдо на
/// кінець, Дт» scrolled under it (вада 0.18.0, п. 1).
int keyColumnsOf(List<ReportColumn> columns, List<ColumnSpan> spans) {
  if (columns.length < 2) return 0;
  var count = spans.isEmpty ? 1 : spans.last.count;
  if (spans.isEmpty) {
    final group = labelGroupOf(columns.last.label);
    if (group != null) {
      // A text column ends the run: only amounts are key columns.
      bool joins(ReportColumn c) =>
          c.type.isNumeric && labelGroupOf(c.label) == group;
      while (count < columns.length - 1 &&
          joins(columns[columns.length - 1 - count])) {
        count++;
      }
    }
  }
  final key = columns.skip(columns.length - count);
  return key.every((c) => c.type.isNumeric) ? count : 0;
}

/// The group a one-tier label names before its last comma: «Сальдо на
/// кінець» of «Сальдо на кінець, Кт»; `null` for a label without one.
String? labelGroupOf(String label) {
  final i = label.lastIndexOf(',');
  if (i <= 0) return null;
  final group = label.substring(0, i).trim();
  return group.isEmpty ? null : group;
}

/// A cell the context menu was opened on.
typedef ReportCellRef = ({
  ReportRow row,
  ReportColumn column,
  DrillTarget? drill,
  String text,
  // The entries «Копіювати в буфер», «Копіювати з заголовками», «Копіювати
  // рядок», «Копіювати таблицю» of the menu.
  TableCopyActions copy,
});

/// Copies the cells [rows] × [columns] of the [visible] rows of [result] (in
/// on-screen order) to the clipboard as TSV and shows the copy snack bar.
/// [headers] puts the «група / мітка» line first; [totals] puts the «Разом»
/// line last if the report has totals; [wholeRows] copies rows with every
/// column («Скопійовано N рядків»). This is the one copying rule for a report,
/// used by the table (Ctrl+C, its menu) and the page's «⋮».
Future<void> copyReportRows(
  BuildContext context,
  ReportResult result,
  List<VisibleRow> visible, {
  required List<int> rows,
  required List<int> columns,
  bool headers = false,
  bool totals = false,
  bool wholeRows = false,
}) {
  final cols = result.columns;
  String cell(int r, int c) {
    if (r < 0 || r >= visible.length || c < 0 || c >= cols.length) return '';
    final col = cols[c];
    return reportCellCopy(col, visible[r].row.cells[col.key]);
  }

  return copyTableText(
    context,
    tableTsv(
      rows: rows,
      columns: columns,
      cell: cell,
      header: headers ? (c) => flatColumnLabel(cols[c]) : null,
      footer: totals && result.hasColumnTotals
          ? [
              for (final c in columns)
                switch (result.totals[cols[c].key]) {
                  null => c == 0 ? 'Разом' : '',
                  final v => reportCellCopy(cols[c], v),
                },
            ]
          : null,
    ),
    rows: rows.length,
    columns: columns.length,
    wholeRows: wholeRows,
  );
}

/// A report's «Копіювати таблицю»: the [visible] rows (what the screen shows,
/// in its order; a folded group is not copied) with every column, the header
/// line and «Разом». This is what Ctrl+A and Ctrl+Shift+C give in the table.
Future<void> copyReportTable(
  BuildContext context,
  ReportResult result,
  List<VisibleRow> visible,
) async {
  if (visible.isEmpty || result.columns.isEmpty) return;
  await copyReportRows(
    context,
    result,
    visible,
    rows: [for (var r = 0; r < visible.length; r++) r],
    columns: [for (var c = 0; c < result.columns.length; c++) c],
    headers: true,
    totals: true,
    wholeRows: true,
  );
}

/// Hierarchical report table with expand/collapse, cell selection and
/// drill-down (click on a highlighted cell or Enter).
///
/// Keys: arrows move the cell cursor, Enter drills down, Space / + / − expand
/// or collapse the current row, `*` expands every group, Ctrl+F6 (Alt+F6) opens
/// «Сортувати за…».
///
/// Touch: a tap drills down like a click, and a long press of a finger opens
/// the cell menu like the right button ([onCellMenu]); the tooltips of cells
/// and headers are for the mouse and are off in touch mode.
///
/// Columns with a `group` get a two-tier header; the first column stays in
/// place while the table scrolls horizontally. In a phone window
/// (`DsBreakpoint.isPhone`) the first column is never wider than
/// [phoneFrozenShare] of the table, and its text wraps to [phoneFrozenLines]
/// lines: a row is as tall as its first cell needs («Наростаючим підсумком з
/// початку року» in the book of incomes), and the amounts beside it stay in
/// sight (rather than the book's «Дата» taking half of the phone). A click on a
/// column label sorts the rows within every level of the tree: ↑, ↓, then the
/// column is dropped; a click on another column sorts by it, and rows equal in
/// it keep their order; Shift+click adds the column as the next key
/// ([GridSort]). «Разом» and the balance rows ([ReportRowStyle.total]) keep
/// their places.
///
/// Semantics: the table is `grid:<semanticsId>` (`grid:report`), the row at
/// display position `p` is `grid:report/<p>`, and its cell in column `key` is
/// `grid:report/<p>/<key>` (the report's column keys: `account`, `closing_dr`),
/// so a number is read by the address of its row and column. The totals line is
/// `grid:report/totals`, its cells are `grid:report/totals/<key>`, and a column
/// label is `grid:report/header/<key>`.
class ReportTable extends StatefulWidget {
  const ReportTable({
    super.key,
    required this.result,
    required this.collapsed,
    required this.onToggle,
    required this.onDrill,
    this.autofocus = true,
    this.focusNode,
    this.sort,
    this.onSortChanged,
    this.sortable = true,
    this.onCellMenu,
    this.semanticsId = 'report',
  });

  /// The name of the table in the semantics tree (see the class docs); a
  /// page that shows several reports gives each its own.
  final String semanticsId;

  /// How narrow the first text column gets before the table scrolls sideways
  /// (except on a phone). It has the largest share, so it shrinks first and the
  /// whole report stays visible. While the table fits, its minimum width is the
  /// one from `columnSpecs`.
  static const double squeezedFirstWidth = 160;

  /// The maximum share of the table width that the first (frozen) column takes
  /// in a phone window.
  static const double phoneFrozenShare = 1 / 3;

  /// The maximum number of text lines in the first column in a phone window;
  /// longer text is cut with «…» (the full text is in the cell's tooltip and
  /// semantics).
  static const int phoneFrozenLines = 3;

  final ReportResult result;

  /// The menu of a cell: right button, a long press of a finger, Shift+F10
  /// or the menu key.
  final ValueChanged<ReportCellRef>? onCellMenu;
  final Set<String> collapsed;
  final ValueChanged<String> onToggle;
  final ValueChanged<DrillTarget> onDrill;
  final bool autofocus;

  /// Current order; `null` keeps the rows as the server returned them.
  final GridSort? sort;

  /// Called with the new order on a header click or from the Ctrl+F6
  /// menu; `null` disables sorting.
  final ValueChanged<GridSort?>? onSortChanged;

  /// `ReportMeta.sortable`: chronological reports (account card, journal of
  /// entries) keep the server order and their headers are not clickable.
  final bool sortable;

  /// Focus node owned by the caller, so that it can move the keyboard focus
  /// to the table (e.g. after the report is formed with Ctrl+Enter). An
  /// internal node is used when `null`.
  final FocusNode? focusNode;

  @override
  State<ReportTable> createState() => _ReportTableState();
}

class _ReportTableState extends State<ReportTable> {
  FocusNode? _ownFocus;
  FocusNode get _focus =>
      widget.focusNode ?? (_ownFocus ??= FocusNode(debugLabel: 'report-table'));
  final _vScroll = ScrollController();
  final _hScroll = ScrollController();

  /// The width of the space for the table (its visible part).
  double _viewport = 0;

  /// The number of columns at the right end that stay in view while a table
  /// wider than its space scrolls (0 if none): the report's key amounts,
  /// [keyColumnsOf]. Live-probe вада 11: «Сальдо на кінець, Кт» of the trial
  /// balance was behind the right edge at 820 px.
  int _keyCount = 0;

  /// Their width.
  double _keyWidth = 0;

  /// Whether the first column wraps its text ([ReportTable.phoneFrozenLines]),
  /// which it does in a phone window (set on every layout).
  bool _wrapFirst = false;

  /// The height of each visible row when the first column wraps; `null` means
  /// every row is [DsGridSize.row] (set on every layout).
  List<double>? _heights;

  /// The height of a row by the text of its first cell, its weight and the
  /// room of the text ([_firstCellHeight]).
  final _cellHeights = <(String, bool, double), double>{};
  int _row = 0;
  int _col = 0;

  bool get _canSort => widget.sortable && widget.onSortChanged != null;

  GridSort? get _sort => _canSort ? widget.sort : null;

  /// Whether the result has a tree (set on every build); if so, the first
  /// column keeps room for the indentation and the expand toggle.
  bool _tree = true;

  List<VisibleRow> _rowsFor(ReportTable w) => visibleRows(
    w.result.rows,
    w.collapsed,
    sort: w.sortable && w.onSortChanged != null ? w.sort : null,
    columns: w.result.columns,
  );

  @override
  void didUpdateWidget(ReportTable old) {
    super.didUpdateWidget(old);
    // The cursor stays on the same row when the order changes.
    if (old.sort != widget.sort && identical(old.result, widget.result)) {
      final before = _rowsFor(old);
      if (_row < before.length) {
        final path = before[_row].path;
        final after = _rowsFor(widget);
        final i = after.indexWhere((v) => v.path == path);
        if (i >= 0) _row = i;
      }
    }
  }

  void _setSort(GridSort? sort) => widget.onSortChanged?.call(sort);

  /// «Сортувати за…» (Ctrl+F6): every column ↑ / ↓ and the server order. A
  /// choice sorts by the column, followed by the old keys, as a click on its
  /// header does; with Shift (Shift+Enter, Shift+click) the column becomes the
  /// next key ([GridSort.pick], [GridSort.picked]). The key entries are marked,
  /// with the key's number if there are several.
  Future<void> _sortMenu() async {
    if (!_canSort || columns.isEmpty) return;
    final current = widget.sort;
    final picked = await showAppDialog<((String, bool)?,)>(
      context,
      builder: (context) => Shortcuts(
        // Shift+Enter chooses as Enter does; the choice reads Shift
        shortcuts: const {
          SingleActivator(LogicalKeyboardKey.enter, shift: true):
              ActivateIntent(),
          SingleActivator(LogicalKeyboardKey.numpadEnter, shift: true):
              ActivateIntent(),
        },
        child: DrillMenuDialog<((String, bool)?,)>(
          key: const Key('report-sort-menu'),
          title: 'Сортувати за… (Shift — наступним ключем)',
          size: DialogSize.medium,
          options: [
            DrillMenuOption(
              key: const Key('report-sort-none'),
              value: (null,),
              label: 'Як сформовано (без сортування)',
              selected: current == null,
            ),
            for (final c in columns)
              for (final asc in [true, false])
                DrillMenuOption(
                  key: Key('report-sort-${c.key}-${asc ? 'asc' : 'desc'}'),
                  value: ((c.key, asc),),
                  label: flatColumnLabel(c),
                  subtitle: current?.keyOf(c.key)?.ascending == asc
                      ? switch (current!.rankOf(c.key)) {
                          final rank? => 'Ключ $rank',
                          null => null,
                        }
                      : null,
                  icon: asc ? DsIcons.arrowUp : DsIcons.arrowDown,
                  selected: current?.keyOf(c.key)?.ascending == asc,
                ),
          ],
        ),
      ),
    );
    if (picked == null || !mounted) return;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    _setSort(switch (picked.$1) {
      null => null,
      (final key, final asc) when shift => GridSort.picked(current, key, asc),
      (final key, final asc) => GridSort.pick(current, key, asc),
    });
    _focus.requestFocus();
  }

  @override
  void dispose() {
    _ownFocus?.dispose();
    _vScroll.dispose();
    _hScroll.dispose();
    super.dispose();
  }

  List<ReportColumn> get columns => widget.result.columns;

  void _select(int row, int col, int rowCount) {
    setState(() {
      _row = rowCount == 0 ? 0 : row.clamp(0, rowCount - 1);
      _col = columns.isEmpty ? 0 : col.clamp(0, columns.length - 1);
    });
    _reveal(_row);
  }

  /// Keeps the visible row [row] in view.
  void _reveal(int row) {
    if (_vScroll.hasClients) {
      final top = _rowTop(row);
      final height = _rowHeight(row);
      final pos = _vScroll.position;
      double? to;
      if (top < pos.pixels) {
        to = top;
      } else if (top + height > pos.pixels + pos.viewportDimension) {
        to = top + height - pos.viewportDimension;
        // Rows of different heights: the list only estimates its end until it
        // has laid them out, the rows know it.
        if (_heights == null) to = math.min(pos.maxScrollExtent, to);
      }
      if (to != null) {
        _vScroll.jumpTo(to);
        if (_heights != null) {
          final target = to;
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (_vScroll.hasClients && _vScroll.offset != target) {
              _vScroll.jumpTo(
                math.min(target, _vScroll.position.maxScrollExtent),
              );
            }
          });
        }
      }
    }
  }

  /// The height of the visible row [i].
  double _rowHeight(int i) {
    final heights = _heights;
    return heights == null || i >= heights.length
        ? DsGridSize.of(context).row
        : heights[i];
  }

  /// Where the visible row [i] starts in the list.
  double _rowTop(int i) {
    final heights = _heights;
    if (heights == null) return i * DsGridSize.of(context).row;
    var top = 0.0;
    for (var k = 0; k < i && k < heights.length; k++) {
      top += heights[k];
    }
    return top;
  }

  /// The heights of [rows] whose first column, [width] wide, wraps its text
  /// ([_wrapFirst]); `null` if all of them fit in one line.
  List<double>? _rowHeights(
    BuildContext context,
    List<VisibleRow> rows,
    double width,
  ) {
    if (columns.isEmpty) return null;
    final first = columns.first;
    final heights = [
      for (final v in rows)
        _firstCellHeight(
          context,
          _text(first, v.row.cells[first.key]),
          bold: v.row.style != ReportRowStyle.normal,
          room:
              width -
              2 * DsGrid.cellPaddingX -
              (_tree
                  ? rowLevel(v) * DsGrid.treeIndent +
                        DsGrid.treeToggleSize +
                        DsSpace.xs
                  : 0),
        ),
    ];
    return heights.any((h) => h > DsGridSize.of(context).row) ? heights : null;
  }

  /// The height of a row whose first cell shows [text] in [room] on up to
  /// [ReportTable.phoneFrozenLines] lines: [DsGridSize.row] for one line; for
  /// more, the lines plus padding above and below them.
  double _firstCellHeight(
    BuildContext context,
    String text, {
    required bool bold,
    required double room,
  }) {
    if (text.isEmpty || room <= 0) return DsGridSize.of(context).row;
    return _cellHeights.putIfAbsent((text, bold, room), () {
      final style = DefaultTextStyle.of(context).style
          .merge(GridStyle.of(context).cellText(emphasis: bold));
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: ReportTable.phoneFrozenLines,
        ellipsis: '…',
      )..layout(maxWidth: room);
      final lines = painter.computeLineMetrics().length;
      final height = painter.height;
      painter.dispose();
      if (lines <= 1) return DsGridSize.of(context).row;
      return math.max(DsGridSize.of(context).row, height + 2 * DsSpace.xs);
    });
  }

  KeyEventResult _onKey(KeyEvent event, List<VisibleRow> rows) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    // Ctrl+F6, or Alt+F6 when the browser takes Ctrl+F6.
    if (key == LogicalKeyboardKey.f6 &&
        (HardwareKeyboard.instance.isControlPressed ||
            HardwareKeyboard.instance.isAltPressed)) {
      if (!_canSort) return KeyEventResult.ignored;
      unawaited(_sortMenu());
      return KeyEventResult.handled;
    }
    if ((HardwareKeyboard.instance.isControlPressed ||
            HardwareKeyboard.instance.isAltPressed) &&
        (key == LogicalKeyboardKey.pageUp ||
            key == LogicalKeyboardKey.pageDown)) {
      // Ctrl+PgUp / Ctrl+PgDn and Alt+PgUp / Alt+PgDn switch the tabs
      // around the report (TabKeys).
      return KeyEventResult.ignored;
    }
    if (rows.isEmpty) return KeyEventResult.ignored;
    // The copying: Ctrl+C, Ctrl+Shift+C, Ctrl+A, Shift+arrows; a
    // move without Shift drops the range.
    if (_selectionKey(event, rows) case final result?) return result;
    final current = rows[_row.clamp(0, rows.length - 1)];
    if (widget.onCellMenu != null &&
        columns.isNotEmpty &&
        (key == LogicalKeyboardKey.contextMenu ||
            (key == LogicalKeyboardKey.f10 &&
                HardwareKeyboard.instance.isShiftPressed))) {
      _openMenu(current.row, _col.clamp(0, columns.length - 1));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowDown) {
      _select(_row + 1, _col, rows.length);
    } else if (key == LogicalKeyboardKey.arrowUp) {
      _select(_row - 1, _col, rows.length);
    } else if (key == LogicalKeyboardKey.arrowRight) {
      _select(_row, _col + 1, rows.length);
    } else if (key == LogicalKeyboardKey.arrowLeft) {
      _select(_row, _col - 1, rows.length);
    } else if (key == LogicalKeyboardKey.pageDown) {
      _select(_row + 20, _col, rows.length);
    } else if (key == LogicalKeyboardKey.pageUp) {
      _select(_row - 20, _col, rows.length);
    } else if (key == LogicalKeyboardKey.home) {
      _select(0, _col, rows.length);
    } else if (key == LogicalKeyboardKey.end) {
      _select(rows.length - 1, _col, rows.length);
    } else if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      // Ctrl+Enter (⌘↵ on a Mac) forms the report.
      if (AppCommands.primaryHeld) return KeyEventResult.ignored;
      final target = columns.isEmpty
          ? null
          : current.row.drill[columns[_col].key];
      if (target == null) return KeyEventResult.ignored;
      widget.onDrill(target);
    } else if (key == LogicalKeyboardKey.asterisk ||
        key == LogicalKeyboardKey.numpadMultiply ||
        event.character == '*') {
      if (!hasExpandableRows(widget.result.rows)) {
        return KeyEventResult.ignored;
      }
      _expandAll(current.path);
    } else if (key == LogicalKeyboardKey.space ||
        key == LogicalKeyboardKey.add ||
        key == LogicalKeyboardKey.numpadAdd ||
        key == LogicalKeyboardKey.minus ||
        key == LogicalKeyboardKey.numpadSubtract) {
      if (!current.row.hasChildren) return KeyEventResult.ignored;
      final isCollapsed = widget.collapsed.contains(current.path);
      final wantCollapse =
          key == LogicalKeyboardKey.minus ||
          key == LogicalKeyboardKey.numpadSubtract;
      final wantExpand =
          key == LogicalKeyboardKey.add || key == LogicalKeyboardKey.numpadAdd;
      if ((wantCollapse && isCollapsed) || (wantExpand && !isCollapsed)) {
        return KeyEventResult.handled;
      }
      widget.onToggle(current.path);
    } else {
      return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  /// `*`: opens every group of the report, like «Розгорнути все» in the bar.
  /// The parent owns [ReportTable.collapsed], so each closed group goes through
  /// [ReportTable.onToggle]; the cursor stays on the row at [path] while the
  /// rows above it open.
  void _expandAll(String path) {
    final closed = widget.collapsed.intersection(
      expandablePaths(widget.result.rows),
    );
    if (closed.isEmpty) return;
    final after = visibleRows(
      widget.result.rows,
      widget.collapsed.difference(closed),
      sort: _sort,
      columns: widget.result.columns,
    );
    final at = after.indexWhere((v) => v.path == path);
    setState(() => _row = at < 0 ? 0 : at);
    for (final p in closed) {
      widget.onToggle(p);
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _select(_row, _col, after.length);
    });
  }

  void _openMenu(ReportRow row, int c) {
    final col = columns[c];
    final r = _row;
    widget.onCellMenu?.call((
      row: row,
      column: col,
      drill: row.drill[col.key],
      text: _text(col, row.cells[col.key]),
      copy: _copyActions(r),
    ));
  }

  // ---- copying -------------------------------------------------

  /// The range selected beyond the cursor (Shift+arrows, Shift+click, a
  /// drag of the mouse, Ctrl+A): what Ctrl+C copies. Rows are the visible
  /// rows in the order of the screen.
  final _range = TableSelectionModel();

  /// A Shift+click of the mouse: the tap that follows it neither drills
  /// nor moves the cursor.
  bool _shiftPress = false;

  bool _takeShiftPress() {
    final was = _shiftPress;
    _shiftPress = false;
    return was;
  }

  /// The visible rows of the last build.
  List<VisibleRow> _visible = const [];

  TablePos get _cursor => (row: _row, col: _col);

  /// Ctrl+C (Ctrl+Shift+C sets [headers]): copies the range, or the cell under
  /// the cursor, as TSV; with every row selected (Ctrl+A), the «Разом» line is
  /// included too.
  Future<void> _copySelection({bool headers = false}) async {
    final range = _range.rangeOr(_cursor, _visible.length, columns.length);
    if (range == null) return;
    final whole =
        range.rowCount == _visible.length &&
        range.columnCount == columns.length;
    await copyReportRows(
      context,
      widget.result,
      _visible,
      rows: range.rows,
      columns: range.columns,
      headers: headers,
      totals: whole,
      wholeRows: range.columnCount == columns.length,
    );
  }

  /// The copy entries of the cell menu for visible row [r].
  TableCopyActions _copyActions(int r) => TableCopyActions(
    copy: () => unawaited(_copySelection()),
    copyWithHeaders: () => unawaited(_copySelection(headers: true)),
    copyRow: () => unawaited(
      copyReportRows(
        context,
        widget.result,
        _visible,
        rows: [r],
        columns: [for (var c = 0; c < columns.length; c++) c],
        wholeRows: true,
      ),
    ),
    copyTable: () =>
        unawaited(copyReportTable(context, widget.result, _visible)),
  );

  /// Handles the table's Ctrl+C, Ctrl+Shift+C, Ctrl+A and Shift+arrows; a move
  /// without Shift drops the range. `null` lets the key pass on.
  KeyEventResult? _selectionKey(KeyEvent event, List<VisibleRow> rows) {
    final command = TableKeys.commandOf(event, context: context);
    if (command != null && _focus.hasPrimaryFocus) {
      switch (command) {
        case TableKeyCommand.copy:
          unawaited(_copySelection());
        case TableKeyCommand.copyWithHeaders:
          unawaited(_copySelection(headers: true));
        case TableKeyCommand.selectAll:
          setState(() => _range.all(rows.length));
      }
      return KeyEventResult.handled;
    }
    if (TableKeys.isExtend(event) && columns.isNotEmpty) {
      final at = _range.value?.extent ?? _cursor;
      final last = rows.length - 1;
      final to = switch (event.logicalKey) {
        LogicalKeyboardKey.arrowDown => (row: at.row + 1, col: at.col),
        LogicalKeyboardKey.arrowUp => (row: at.row - 1, col: at.col),
        LogicalKeyboardKey.arrowLeft => (row: at.row, col: at.col - 1),
        LogicalKeyboardKey.arrowRight => (row: at.row, col: at.col + 1),
        LogicalKeyboardKey.home => (row: 0, col: at.col),
        LogicalKeyboardKey.end => (row: last, col: at.col),
        LogicalKeyboardKey.pageDown => (row: at.row + 20, col: at.col),
        _ => (row: at.row - 20, col: at.col),
      };
      final cell = (
        row: to.row.clamp(0, last),
        col: to.col.clamp(0, columns.length - 1),
      );
      setState(() => _range.extend(_cursor, cell));
      _reveal(cell.row);
      return KeyEventResult.handled;
    }
    if (TableKeys.isMove(event) && _range.clear()) setState(() {});
    return null;
  }

  /// Wraps the cell [child] of visible row [r] ([row]), column [c], with the
  /// range fill; the mouse press that starts a drag (the cell becomes current
  /// immediately) or, with Shift, extends the range to it; the drag over it;
  /// the copy menu on the right button unless the page has its own menu; and
  /// the cell menu on a long press of a finger (the page's or the copy menu).
  ///
  /// The long press is handled here, above the cell's tooltip: the tooltips are
  /// for the mouse (the table's `TooltipVisibility`), and showing or hiding a
  /// `Tooltip` changes the tree under it. The first long touch after the mouse
  /// switches the layout to touch mode at the hand-over (300 ms), before the
  /// long press (500 ms), so a recognizer under the tooltip would be rebuilt
  /// there and lose the finger.
  Widget _rangeCell(ReportRow row, int r, int c, int rowCount, Widget child) {
    Widget cell = Listener(
      behavior: HitTestBehavior.translucent,
      onPointerDown: (event) {
        if (!TableKeys.isMousePress(event)) return;
        _focus.requestFocus();
        if (TableKeys.shift) {
          _shiftPress = true;
          setState(() => _range.extend(_cursor, (row: r, col: c)));
          return;
        }
        _shiftPress = false;
        _range.startDrag((row: r, col: c));
        _select(r, c, rowCount);
      },
      onPointerUp: (_) => _range.endDrag(),
      onPointerCancel: (_) => _range.endDrag(),
      child: TableRangeMark(
        selected: _range.contains(r, c, columns.length),
        focused: _focus.hasFocus,
        onDragOver: () {
          if (_range.dragTo((row: r, col: c))) setState(() {});
        },
        child: child,
      ),
    );
    if (widget.onCellMenu == null) {
      void menu(Offset position) {
        _focus.requestFocus();
        if (!_range.contains(r, c, columns.length)) {
          _range.clear();
          _select(r, c, rowCount);
        }
        unawaited(
          showEntryMenu(
            context,
            position: position,
            entries: tableCopyEntries(context, _copyActions(r)),
          ),
        );
      }

      // The tap comes from the cell below; this menu adds no separate «tap» to
      // the semantics tree.
      cell = MenuClick(
        onMenu: menu,
        // A finger opens the same menu by a long press, including the first one
        // after mouse use; a long-held mouse still drills down like a click.
        child: FingerLongPress(
          onLongPressStart: (d) => menu(d.globalPosition),
          child: cell,
        ),
      );
      return cell;
    }
    // A finger opens the page's menu by a long press, as the right button does;
    // a long-held mouse still drills down like a click.
    return FingerLongPress(
      onLongPressStart: (_) {
        _focus.requestFocus();
        _select(r, c, rowCount);
        _openMenu(row, c);
      },
      child: cell,
    );
  }

  /// Column widths. A value column (account codes, amounts and quantities,
  /// dates) is as wide as its widest value as shown (formatted, with the
  /// totals, in the bold of a totals row), measured with the actual text of a
  /// cell ([GridStyle.cellWidth]). There is no upper limit, so a sum is never
  /// cut: a character-count estimate of 84–140 px would cut a turnover of
  /// «12 345 678,90». The first column also holds the tree (indentation and the
  /// expand toggle), but only if the report has one. The first text column
  /// takes the largest share; the other text columns share the rest by the
  /// length of their texts (flex 1–4): short ones (`Дт`, codes) start from 64,
  /// longer ones from 100. Measured once per result and text scale.
  List<({double? width, int flex, double minWidth})> columnSpecs(
    BuildContext context,
    ReportResult result,
  ) {
    final scope = (result, MediaQuery.textScalerOf(context));
    if (identical(_specsFor?.$1, result) && _specsFor?.$2 == scope.$2) {
      return _specs;
    }
    final cols = result.columns;
    final tree = hasTree(result.rows) ? _maxDepth(result.rows) * 16.0 + 20 : 0;
    ({double? width, int flex, double minWidth}) fixed(int i, double w) =>
        (width: w + (i == 0 ? tree : 0), flex: 0, minWidth: w);
    double measured(ReportColumn c) => GridStyle.cellWidth(
      context,
      _longestTexts(result, c),
      numeric: c.type.isNumeric,
      emphasis: true,
    );
    _specsFor = scope;
    return _specs = [
      for (var i = 0; i < cols.length; i++)
        if (cols[i].type == FieldKind.account ||
            _isCodeColumn(result.rows, cols[i].key) ||
            cols[i].type.isNumeric ||
            cols[i].type == FieldKind.date)
          fixed(i, measured(cols[i]))
        else if (i == 0)
          (width: null, flex: 4, minWidth: 240.0)
        else
          _textSpec(_textLength(result.rows, cols[i]), cols[i].label),
    ];
  }

  (ReportResult, TextScaler)? _specsFor;
  List<({double? width, int flex, double minWidth})> _specs = const [];

  /// The longest texts of the column as shown (formatted, with the totals):
  /// those within one character of the longest. With tabular figures a longer
  /// text is never narrower.
  static List<String> _longestTexts(ReportResult result, ReportColumn c) {
    final texts = <String>[];
    void add(Object? v) {
      if (v != null) texts.add(Fmt.byKind(c.type, v));
    }

    void walk(List<ReportRow> list) {
      for (final r in list) {
        add(r.cells[c.key]);
        walk(r.children);
      }
    }

    walk(result.rows);
    add(result.totals[c.key]);
    final longest = texts.fold<int>(0, (m, t) => t.length > m ? t.length : m);
    return [
      for (final t in texts)
        if (t.length >= longest - 1) t,
    ];
  }

  /// Widens [specs] so that every column label is shown whole in two lines,
  /// without «…» or a broken word («Таблиці»): a fixed column (amounts,
  /// quantities, dates, codes) grows to the width of its label in two lines,
  /// however long (shortening a label longer than [DsGrid.labelColumnMaxWidth]
  /// is still up to the model, with the full name in the column's hint). The
  /// widths from [columnSpecs] come from the values: a column of «0» under
  /// «Днів стажу для відпустки» would be 84 px and cut its label.
  List<({double? width, int flex, double minWidth})> _fitLabels(
    BuildContext context,
    List<({double? width, int flex, double minWidth})> specs,
  ) {
    return [
      for (var i = 0; i < specs.length; i++)
        if (i >= columns.length)
          specs[i]
        else
          _fitLabel(
            specs[i],
            math.max(
              _labelWidthOf(context, columns[i].label),
              // The first column also holds the word of the totals row.
              i == 0 &&
                      widget.result.hasColumnTotals &&
                      widget.result.totals[columns[i].key] == null
                  ? _labelWidthOf(context, _totalLabel)
                  : 0,
            ),
          ),
    ];
  }

  static ({double? width, int flex, double minWidth}) _fitLabel(
    ({double? width, int flex, double minWidth}) spec,
    double label,
  ) {
    final width = spec.width;
    // A flexible (text) column shares the rest of the table and is wide;
    // its least width already keeps its longest word ([_textSpec]).
    if (width == null) return spec;
    // The label whole in two lines, however long.
    final need = label;
    return (
      width: math.max(width, need),
      flex: spec.flex,
      minWidth: math.max(spec.minWidth, need),
    );
  }

  /// [GridStyle.labelWidth] of a label, measured once per label and text
  /// style.
  double _labelWidthOf(BuildContext context, String label) =>
      _labelWidths[label] ??= GridStyle.labelWidth(context, label);

  final _labelWidths = <String, double>{};

  /// The word of the totals row, in its first cell.
  static const _totalLabel = 'Разом';

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The theme or the text scale may have changed.
    _labelWidths.clear();
    _cellHeights.clear();
  }

  /// The report has a tree: some row has children or is indented.
  static bool hasTree(List<ReportRow> rows) =>
      rows.any((r) => r.hasChildren || r.level > 0);

  static ({double? width, int flex, double minWidth}) _textSpec(
    int length,
    String label,
  ) {
    final word = label
        .split(RegExp(r'\s+'))
        .fold<int>(0, (m, w) => w.length > m ? w.length : m);
    return (
      width: null,
      flex: (length / 12).ceil().clamp(1, 4),
      minWidth: math.max(length <= 8 ? 64.0 : 100.0, word * 7.5 + 20),
    );
  }

  /// Longest text of the column: its cells (the whole tree) or half of its
  /// label (labels wrap to two lines).
  static int _textLength(List<ReportRow> rows, ReportColumn c) {
    var max = (c.label.length / 2).ceil();
    void walk(List<ReportRow> list) {
      for (final r in list) {
        final v = r.cells[c.key];
        if (v != null && v.toString().length > max) max = v.toString().length;
        walk(r.children);
      }
    }

    walk(rows);
    return max;
  }

  static int _maxDepth(List<ReportRow> rows, [int depth = 0]) {
    var max = 0;
    for (final r in rows) {
      final d = r.level > depth ? r.level : depth;
      if (d > max) max = d;
      if (r.hasChildren) {
        final c = _maxDepth(r.children, depth + 1);
        if (c > max) max = c;
      }
    }
    return max;
  }

  // A code or a number of digits (an account, a registry number of
  // «000000000001»): measured whole, never cut.
  static final _code = RegExp(r'^[\d\s\u00a0.,/-]{1,24}$');

  /// Whether every non-empty value in the column is a digit code (`281`,
  /// `3611`, a registry number).
  static bool _isCodeColumn(List<ReportRow> rows, String key) {
    var seen = false;
    bool walk(List<ReportRow> list) {
      for (final r in list) {
        final v = r.cells[key];
        if (v != null && v.toString().isNotEmpty) {
          if (!_code.hasMatch(v.toString())) return false;
          seen = true;
        }
        if (!walk(r.children)) return false;
      }
      return true;
    }

    return walk(rows) && seen;
  }

  String _text(ReportColumn c, Object? v) =>
      v == null ? '' : Fmt.byKind(c.type, v);

  /// Height of the column-label tier: one line, or two if a label does not fit
  /// its column (set on every layout).
  double _labelHeight = DsSize.gridHeader;

  /// Lines of a label in the label tier.
  int _labelLines = 1;

  double get _groupHeight => DsGridSize.of(context).groupHeader;

  @override
  Widget build(BuildContext context) {
    final rows = _rowsFor(widget);
    // For copying: a range over different rows (a collapsed group, another
    // order, a regenerated report) is dropped, since a path identifies a row
    // only within one result.
    _range.draw(
      rowCount: rows.length,
      rowAt: (r) => rows[r].path,
      columns: [widget.result, ...columns],
    );
    final spans = columnSpans(columns);
    final specs = columnSpecs(context, widget.result);
    _tree = hasTree(widget.result.rows);
    return withSemanticsId(_gridId, _table(context, rows, spans, specs));
  }

  /// The table's `grid:<semanticsId>` in the semantics tree.
  String get _gridId => 'grid:${widget.semanticsId}';

  Widget _table(
    BuildContext context,
    List<VisibleRow> rows,
    List<ColumnSpan> spans,
    List<({double? width, int flex, double minWidth})> specs,
  ) {
    _visible = rows;
    return Focus(
      focusNode: _focus,
      autofocus: widget.autofocus,
      onKeyEvent: (_, e) => _onKey(e, rows),
      child: ListenableBuilder(
        listenable: _focus,
        builder: (context, _) => LayoutBuilder(
          builder: (context, constraints) {
            // The window of a phone: the first column at most a third of
            // the table, its text wrapped.
            _wrapFirst = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
            final frozenMax =
                constraints.maxWidth * ReportTable.phoneFrozenShare;
            var fitted = _fitLabels(context, specs);
            if (_wrapFirst && fitted.isNotEmpty) {
              var first = fitted.first;
              // A text column is as wide as its longest text, up to the third
              // (where it wraps), rather than taking the largest share of the
              // table: a return's «Рядок» («01», «14.1») leaves its room to
              // «Показник».
              if (first.width == null) {
                final least = _textSpec(
                  _textLength(widget.result.rows, columns.first),
                  columns.first.label,
                ).minWidth;
                final wants =
                    _textLength(widget.result.rows, columns.first) * 7.5 +
                    2 * DsGrid.cellPaddingX;
                final w = math.max(least, math.min(wants, frozenMax));
                first = (width: w, flex: 0, minWidth: w);
              }
              fitted = [_capped(first, frozenMax), ...fitted.skip(1)];
            }
            var widths = layoutReportColumns(fitted, constraints.maxWidth);
            var total = widths.fold<double>(0, (a, b) => a + b);
            if (!_wrapFirst &&
                total > constraints.maxWidth &&
                fitted.isNotEmpty &&
                fitted.first.width == null) {
              // The first text column gives up some of its width before the
              // table scrolls, so a report a few dozen pixels wider than its
              // space still fits with nothing hidden.
              fitted = [
                (
                  width: null,
                  flex: fitted.first.flex,
                  minWidth: math.min(
                    fitted.first.minWidth,
                    ReportTable.squeezedFirstWidth,
                  ),
                ),
                ...fitted.skip(1),
              ];
              widths = layoutReportColumns(fitted, constraints.maxWidth);
              total = widths.fold<double>(0, (a, b) => a + b);
            }
            if (_wrapFirst &&
                total > constraints.maxWidth &&
                widths.first > frozenMax) {
              // The first text column got its share before the others reached
              // their least widths.
              total -= widths.first - frozenMax;
              widths = [frozenMax, ...widths.skip(1)];
            }
            final scrolls = total > constraints.maxWidth;
            final key = keyColumnsOf(columns, spans);
            final keyWidth = widths
                .skip(widths.length - key)
                .fold<double>(0, (a, b) => a + b);
            // Only while there is room left for the rest to scroll. A header
            // whose first column is a group scrolls as a whole, so its key
            // columns cannot stay either.
            final fits =
                key > 0 &&
                (spans.isEmpty || spans.first.group == null) &&
                key < columns.length &&
                widths.first + keyWidth <= constraints.maxWidth * _keyShareMax;
            _keyCount = scrolls && fits ? key : 0;
            _keyWidth = _keyCount > 0 ? keyWidth : 0;
            if (_keyCount > 0) {
              // The key columns lie over no part of the column next to them.
              widths = snapToKeyColumns(
                fitted,
                widths,
                key: _keyCount,
                place: constraints.maxWidth,
                firstKeeps: _wrapFirst,
              );
              total = widths.fold<double>(0, (a, b) => a + b);
            }
            _labelLines = GridStyle.headerLines(context, [
              for (final c in columns) c.label,
            ], widths);
            _labelHeight = GridStyle.headerHeightOf(context, _labelLines);
            final width = math.max(total, constraints.maxWidth);
            _viewport = constraints.maxWidth;
            _heights = _wrapFirst && widths.isNotEmpty
                ? _rowHeights(context, rows, widths.first)
                : null;
            final heights = _heights;
            Widget table = SizedBox(
              width: width,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  // A press on the header (a sort, a group) leaves the keyboard
                  // in the table, like a press on a cell: Ctrl+A, Ctrl+C and
                  // the arrows keep working right after sorting.
                  tableHeaderKeyboard(
                    focus: _focus,
                    child: _header(context, widths, spans, scrolls),
                  ),
                  Expanded(
                    child: rows.isEmpty
                        ? const EmptyState(
                            message: 'Немає даних за вибраними параметрами',
                            dense: true,
                          )
                        : ListView.builder(
                            controller: _vScroll,
                            itemExtent: heights == null
                                ? DsGridSize.of(context).row
                                : null,
                            itemExtentBuilder: heights == null
                                ? null
                                : (i, _) => i < heights.length
                                      ? heights[i]
                                      : DsGridSize.of(context).row,
                            itemCount: rows.length,
                            itemBuilder: (context, i) =>
                                _rowWidget(context, rows, i, widths, scrolls),
                          ),
                  ),
                  if (widget.result.hasColumnTotals)
                    _totals(context, widths, scrolls),
                ],
              ),
            );
            // A long press of a finger is the menu of the cell, not a
            // tooltip. Always there: the switch of the mode
            // does not rebuild the rows under a gesture.
            table = TooltipVisibility(
              visible: InputModeScope.of(context) != InputMode.touch,
              child: table,
            );
            if (!scrolls) return table;
            // The thumb stays visible under «Разом» to show that a report wider
            // than the window has columns off screen.
            return Scrollbar(
              controller: _hScroll,
              thumbVisibility: true,
              child: SingleChildScrollView(
                controller: _hScroll,
                scrollDirection: Axis.horizontal,
                padding: const EdgeInsets.only(bottom: DsGrid.thumbPlace),
                child: table,
              ),
            );
          },
        ),
      ),
    );
  }

  /// Limits [spec] of the first column to [max]: the minimum width and a fixed
  /// width are cut to it; a share of the rest stays a share.
  static ({double? width, int flex, double minWidth}) _capped(
    ({double? width, int flex, double minWidth}) spec,
    double max,
  ) => (
    width: spec.width == null ? null : math.min(spec.width!, max),
    flex: spec.flex,
    minWidth: math.min(spec.minWidth, max),
  );

  /// Opaque background of the frozen first column (it covers the cells
  /// scrolled under it).
  Color _paper(BuildContext context) =>
      Theme.of(context).cardTheme.color ??
      Theme.of(context).colorScheme.surfaceContainerLow;

  /// The most of the place the frozen first column and the key columns
  /// at the right may take together.
  static const _keyShareMax = 0.6;

  /// Lays out [cells] (one per column; the first one is frozen when the table
  /// scrolls horizontally) in a row of [height]. The last [keyCells] cells (the
  /// key columns, [_keyCount]) stay at the right edge of the space while the
  /// rest scrolls.
  Widget _frozenRow({
    required BuildContext context,
    required List<Widget> cells,
    required double firstWidth,
    required double height,
    required bool scrolls,
    Color? background,
    int keyCells = 0,
  }) {
    if (!scrolls || cells.isEmpty) {
      return SizedBox(
        height: height,
        child: Row(children: cells),
      );
    }
    final paper = _paper(context);
    final key = _keyCount > 0 && keyCells > 0 && keyCells < cells.length
        ? keyCells
        : 0;
    final divider = GridStyle.of(context).divider;
    return SizedBox(
      height: height,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          Row(
            children: [
              SizedBox(width: firstWidth),
              ...cells.skip(1).take(cells.length - 1 - key),
              if (key > 0) SizedBox(width: _keyWidth),
            ],
          ),
          if (key > 0)
            ListenableBuilder(
              listenable: _hScroll,
              builder: (context, child) => Positioned(
                left:
                    (_hScroll.hasClients ? _hScroll.offset : 0) +
                    _viewport -
                    _keyWidth,
                top: 0,
                bottom: 0,
                width: _keyWidth,
                child: child!,
              ),
              child: ColoredBox(
                key: const Key('report-key-cells'),
                color: paper,
                child: DecoratedBox(
                  position: DecorationPosition.foreground,
                  decoration: BoxDecoration(border: Border(left: divider)),
                  child: ColoredBox(
                    color: background ?? Colors.transparent,
                    child: Row(
                      children: cells.skip(cells.length - key).toList(),
                    ),
                  ),
                ),
              ),
            ),
          ListenableBuilder(
            listenable: _hScroll,
            builder: (context, child) => Positioned(
              left: _hScroll.hasClients ? _hScroll.offset : 0,
              top: 0,
              bottom: 0,
              width: firstWidth,
              child: child!,
            ),
            child: ColoredBox(
              key: const Key('report-frozen-cell'),
              color: paper,
              child: DecoratedBox(
                // In front of the row's stripe, so every row shows it.
                position: DecorationPosition.foreground,
                decoration: BoxDecoration(
                  border: Border(right: GridStyle.of(context).divider),
                ),
                child: ColoredBox(
                  color: background ?? Colors.transparent,
                  child: cells.first,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// The label of column [c]; [rule] draws the theme's vertical rule along its
  /// left edge (`GridStyle.cellForeground`).
  Widget _labelCell(
    ReportColumn c,
    double width,
    double height, {
    bool rule = true,
  }) {
    final sort = _sort;
    final active = sort?.keyOf(c.key);
    final numeric = c.type.isNumeric;
    // A label spanning both tiers of a grouped header has room for three
    // lines («Обороти за кредитом разом» in «Головна книга»).
    final maxLines = height > _labelHeight ? 3 : _labelLines;
    final align = numeric ? TextAlign.right : TextAlign.left;
    final style = GridStyle.of(context).headerText(sorted: active != null);
    Widget content = active == null
        ? Text(
            c.label,
            maxLines: maxLines,
            overflow: TextOverflow.ellipsis,
            textAlign: align,
            style: style,
          )
        : _SortedLabel(
            label: c.label,
            ascending: active.ascending,
            rank: sort!.rankOf(c.key),
            arrowKey: Key('report-sort-arrow-${c.key}'),
            numeric: numeric,
            maxLines: maxLines,
            style: style,
          );
    content = Container(
      width: width,
      height: height,
      padding: DsGrid.headerPadding,
      alignment: numeric ? Alignment.centerRight : Alignment.centerLeft,
      foregroundDecoration: GridStyle.of(context).cellForeground(rule: rule),
      child: content,
    );
    // The column's hint (its full name, the norm) and how it sorts, but not the
    // label itself: a tooltip never repeats what is visible.
    final tip = [
      ?c.hint,
      if (_canSort)
        'Сортувати за «${c.label}» (клацання — ↑/↓'
            '${AppCommands.byInput(context, keys: ', Shift+клацання — наступним ключем, Ctrl+F6 — меню', touch: '')})',
    ].join('\n');
    // The table's tooltips are for the mouse: in the semantics tree a header
    // announces its name and a cell its value, so a script reads «281», not
    // «Розшифрувати\n281», at the cell's address.
    if (tip.isNotEmpty) {
      content = Tooltip(
        message: tip,
        excludeFromSemantics: true,
        child: content,
      );
    }
    // `grid:<id>/header/<column key>`: what the column is called
    return withSemanticsId(
      '$_gridId/header/${c.key}',
      _canSort
          ? InkWell(
              key: Key('report-header-${c.key}'),
              // Behaves like every table header: the hand cursor and no fill
              // under the mouse (DsHover).
              overlayColor: DsHover.none,
              // The keyboard stays in the table after a click, so Ctrl+A and
              // Ctrl+C keep working. With semantics on, a browser delivers a
              // click as the node's «tap» and drops its pointer events, so
              // `tableHeaderKeyboard` never hears it and the tap itself gives
              // the table focus. The header also has no separate focus for the
              // browser to put there (the keyboard sorts with Ctrl+F6).
              canRequestFocus: false,
              // Shift+click: the next key (GridSort has the rules)
              onTap: () {
                _focus.requestFocus();
                _setSort(
                  HardwareKeyboard.instance.isShiftPressed
                      ? GridSort.cycleAdded(widget.sort, c.key)
                      : GridSort.cycle(widget.sort, c.key),
                );
              },
              child: content,
            )
          : KeyedSubtree(key: Key('report-header-${c.key}'), child: content),
    );
  }

  Widget _header(
    BuildContext context,
    List<double> widths,
    List<ColumnSpan> spans,
    bool scrolls,
  ) {
    final grid = GridStyle.of(context);
    final divider = grid.divider;
    final twoTier = spans.isNotEmpty;
    final height = twoTier ? _labelHeight + _groupHeight : _labelHeight;
    // A frozen first column needs a separate cell; a group that starts at the
    // first column scrolls with the rest.
    final freeze = scrolls && (!twoTier || spans.first.group == null);
    // The theme's vertical rule at a label's left edge: not at the first
    // column, not right of a frozen one or of a group (they have their own line
    // there), and not at the first label of a group.
    bool ruled(int column, {bool afterGroup = false}) =>
        column > 0 && !(freeze && column == 1) && !afterGroup;
    final cells = <Widget>[];
    if (!twoTier) {
      for (var i = 0; i < columns.length; i++) {
        cells.add(_labelCell(columns[i], widths[i], height, rule: ruled(i)));
      }
    } else {
      for (var s = 0; s < spans.length; s++) {
        final span = spans[s];
        if (span.group == null) {
          cells.add(
            _labelCell(
              columns[span.start],
              widths[span.start],
              height,
              rule: ruled(
                span.start,
                afterGroup: s > 0 && spans[s - 1].group != null,
              ),
            ),
          );
          continue;
        }
        final w = [
          for (var i = span.start; i < span.start + span.count; i++) widths[i],
        ];
        cells.add(
          Container(
            key: Key('report-group-${span.start}'),
            decoration: BoxDecoration(
              border: Border(left: divider, right: divider),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Container(
                  width: w.fold<double>(0, (a, b) => a + b) - 2,
                  height: _groupHeight,
                  padding: DsGrid.cellPadding,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(border: Border(bottom: divider)),
                  // The whole name of the group only when it is cut.
                  child: OverflowText(span.group!, style: grid.headerText()),
                ),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    for (var k = 0; k < span.count; k++)
                      _labelCell(
                        columns[span.start + k],
                        // The borders of the group take 2 px.
                        w[k] - (k == 0 ? 1 : 0) - (k == span.count - 1 ? 1 : 0),
                        _labelHeight,
                        rule: k > 0,
                      ),
                  ],
                ),
              ],
            ),
          ),
        );
      }
    }
    // The line under the header is painted over its last pixel, as in the
    // other grids: the header is exactly as high as its tiers.
    return Container(
      color: grid.headerColor,
      foregroundDecoration: BoxDecoration(border: Border(bottom: divider)),
      child: _frozenRow(
        context: context,
        cells: cells,
        firstWidth: widths.isEmpty ? 0 : widths.first,
        height: height,
        scrolls: freeze,
        background: grid.headerColor,
        // The key columns are one cell of the header: the last group, or the
        // last label.
        keyCells: twoTier ? 1 : _keyCount,
      ),
    );
  }

  Widget _rowWidget(
    BuildContext context,
    List<VisibleRow> rows,
    int i,
    List<double> widths,
    bool scrolls,
  ) {
    final grid = GridStyle.of(context);
    final v = rows[i];
    final style = v.row.style;
    final bold = style != ReportRowStyle.normal;
    final bg = switch (style) {
      ReportRowStyle.group => grid.groupRowColor,
      ReportRowStyle.total => grid.totalRowColor,
      ReportRowStyle.normal => grid.rowColor(),
    };
    final level = rowLevel(v);
    return withSemanticsId(
      '$_gridId/$i',
      Container(
        decoration: grid.rowBackground(
          color: bg,
          columns: _rowEdges(v.row, widths, scrolls),
        ),
        child: _frozenRow(
          context: context,
          cells: [
            for (var c = 0; c < columns.length; c++)
              _cell(
                context,
                v,
                i,
                c,
                widths[c],
                bold,
                level,
                rows.length,
                spill: _spill(v.row, c, widths, scrolls),
              ),
          ],
          firstWidth: widths.isEmpty ? 0 : widths.first,
          height: _rowHeight(i),
          scrolls: scrolls,
          background: bg,
          keyCells: _keyCount,
        ),
      ),
    );
  }

  /// Where the theme paints the vertical rules of [row]: between its columns,
  /// except under a text that spills over the empty cells right of it
  /// ([_spill]) and right of a frozen first column, which has its own line.
  List<double> _rowEdges(ReportRow row, List<double> widths, bool scrolls) {
    final out = <double>[];
    var x = 0.0;
    // The x up to which a spilled text runs.
    var covered = 0.0;
    for (var c = 0; c < widths.length; c++) {
      if (c > 0 && x >= covered && !(scrolls && c == 1)) out.add(x);
      final spill = _spill(row, c, widths, scrolls);
      if (spill > 0) covered = x + widths[c] + spill;
      x += widths[c];
    }
    return out;
  }

  /// The room a text cell may spill into: the widths of the empty cells to its
  /// right (no value, no drill-down), so that the label of a balance or totals
  /// row («Сальдо на початок», «Обороти за період») is shown whole, as in BAS,
  /// instead of being cut to «Сальдо на поч…». So is the label of a group («104
  /// Машини та обладнання») in the first column, unless it is frozen (the table
  /// [scrolls] under it) or wraps by itself ([_wrapFirst]).
  double _spill(ReportRow row, int c, List<double> widths, bool scrolls) {
    final col = columns[c];
    if (col.type.isNumeric || (c == 0 && (scrolls || _wrapFirst))) return 0;
    final value = row.cells[col.key];
    if (value == null || value.toString().isEmpty) return 0;
    var extra = 0.0;
    for (var k = c + 1; k < columns.length; k++) {
      final next = row.cells[columns[k].key];
      if ((next != null && next.toString().isNotEmpty) ||
          row.drill.containsKey(columns[k].key)) {
        break;
      }
      extra += widths[k];
    }
    return extra;
  }

  /// The cell of column [c] in visible row [r]: the node
  /// `grid:<id>/<r>/<column key>`, which announces the value shown.
  Widget _cell(
    BuildContext context,
    VisibleRow v,
    int r,
    int c,
    double width,
    bool bold,
    int level,
    int rowCount, {
    double spill = 0,
  }) => Semantics(
    identifier: '$_gridId/$r/${columns[c].key}',
    container: true,
    // The cell under the cursor announces it.
    selected: _focus.hasFocus && r == _row && c == _col ? true : null,
    child: _rangeCell(
      v.row,
      r,
      c,
      rowCount,
      _cellBody(context, v, r, c, width, bold, level, rowCount, spill: spill),
    ),
  );

  /// Whether [text] laid out [width] wide is cut (more lines than it may
  /// have).
  static bool _cut(BuildContext context, Text text, double width) {
    final value = text.data ?? '';
    if (value.isEmpty || width <= 0) return false;
    final painter = TextPainter(
      text: TextSpan(
        text: value,
        style: DefaultTextStyle.of(context).style.merge(text.style),
      ),
      maxLines: text.maxLines,
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    )..layout(maxWidth: width);
    final cut = painter.didExceedMaxLines;
    painter.dispose();
    return cut;
  }

  Widget _cellBody(
    BuildContext context,
    VisibleRow v,
    int r,
    int c,
    double width,
    bool bold,
    int level,
    int rowCount, {
    double spill = 0,
  }) {
    final grid = GridStyle.of(context);
    final scheme = grid.scheme;
    final col = columns[c];
    final drill = v.row.drill[col.key];
    // Only the main cell of a row is drawn as a link; the cells that lead where
    // it leads click alike, with the hand cursor.
    final marked = v.row.marksDrill(col.key);
    final selected = _focus.hasFocus && r == _row && c == _col;
    final numeric = col.type.isNumeric;
    final value = _text(col, v.row.cells[col.key]);
    final format = v.row.styleOf(col.key);
    final look = format == null ? null : gridLookOf(format);
    final lookStyle = look == null ? null : grid.lookText(look);
    final text = Text(
      value,
      maxLines: c == 0 && _wrapFirst ? ReportTable.phoneFrozenLines : 1,
      overflow: TextOverflow.ellipsis,
      textAlign: numeric ? TextAlign.right : TextAlign.left,
      style: grid
          .cellText(numeric: numeric, emphasis: bold)
          .merge(lookStyle)
          .copyWith(
            color: marked && lookStyle?.color == null ? scheme.primary : null,
            decoration: marked ? TextDecoration.underline : null,
            decorationColor: scheme.primary.withValues(alpha: 0.4),
          ),
    );
    final lookBg = look == null ? null : grid.lookBackground(look);
    // The room for the text is the cell less its padding (and, in the first
    // column of a tree, its indent and its toggle), plus what it may spill
    // into.
    final room =
        width -
        2 * DsGrid.cellPaddingX +
        spill -
        (c == 0 && _tree
            ? level * DsGrid.treeIndent + DsGrid.treeToggleSize + DsSpace.xs
            : 0);
    // The text is laid out wider than the cell and painted over the empty
    // cells to the right (they paint nothing but a selection border).
    Widget content = spill > 0
        ? OverflowBox(
            alignment: Alignment.centerLeft,
            minWidth: 0,
            maxWidth: math.max(0, room),
            child: text,
          )
        : text;
    if (c == 0 && _tree) {
      final collapsed = widget.collapsed.contains(v.path);
      content = Row(
        children: [
          SizedBox(width: level * DsGrid.treeIndent),
          if (v.row.hasChildren)
            InkWell(
              key: Key('toggle-${v.path}'),
              // Like a header: the tap gives the table focus and the button
              // gets no separate focus; the keyboard folds by ← →.
              canRequestFocus: false,
              onTap: () {
                _focus.requestFocus();
                widget.onToggle(v.path);
              },
              child: Icon(
                collapsed ? DsIcons.docAdd : DsIcons.boxPart,
                size: DsGrid.treeToggleSize,
              ),
            )
          else
            const SizedBox(width: DsGrid.treeToggleSize),
          const SizedBox(width: DsSpace.xs),
          Expanded(child: content),
        ],
      );
    }
    // The tooltip sits inside the cell's tap handler, not around it: tooltips
    // are for the mouse (the table's `TooltipVisibility`), and showing or
    // hiding a `Tooltip` changes the tree below it. The first press after a
    // switch of the mode (a slow click after a finger, a long touch after the
    // mouse) changes the mode at the hand-over (300 ms), so a gesture under the
    // tooltip would be rebuilt there and lose its press. The finger's long
    // press is handled by [_rangeCell], above. A tooltip shows the full value
    // of a cut cell, and nothing else: a cell that opens something signals it
    // with the hand cursor (and its menu: «Розшифрувати», «Відкрити документ»),
    // not with a tooltip on every number the mouse rests on (as little as
    // possible under the mouse).
    final tooltip = numeric || !_cut(context, text, room) ? null : value;
    Widget body = Container(
      width: width,
      height: _rowHeight(r),
      padding: DsGrid.cellPadding,
      alignment: numeric ? Alignment.centerRight : Alignment.centerLeft,
      decoration: selected
          ? BoxDecoration(
              color: grid.selectionColor(focused: true),
              border: grid.cellBorder(cursor: true),
            )
          : (lookBg == null ? null : BoxDecoration(color: lookBg)),
      child: content,
    );
    if (tooltip != null) {
      body = Tooltip(
        message: tooltip,
        excludeFromSemantics: true,
        // On hover only: a finger held on the cell is its menu, even the first
        // one after the mouse, before the tooltips go (as the rows of a list).
        triggerMode: TooltipTriggerMode.manual,
        child: body,
      );
    }
    final cell = GestureDetector(
      key: Key('cell-${v.path}-${col.key}'),
      behavior: HitTestBehavior.opaque,
      onTap: () {
        if (_takeShiftPress()) return; // Shift+click: the range
        _focus.requestFocus();
        _select(r, c, rowCount);
        if (drill != null) widget.onDrill(drill);
      },
      // At the press of the right button; a Ctrl+click of a Mac opens it and
      // does not drill.
      child: MenuClick(
        behavior: HitTestBehavior.opaque,
        onMenu: widget.onCellMenu == null
            ? null
            : (_) {
                _focus.requestFocus();
                _select(r, c, rowCount);
                _openMenu(v.row, c);
              },
        child: body,
      ),
    );
    if (drill == null) return cell;
    return MouseRegion(cursor: SystemMouseCursors.click, child: cell);
  }

  Widget _totals(BuildContext context, List<double> widths, bool scrolls) {
    final grid = GridStyle.of(context);
    // `grid:<id>/totals`, its cells `grid:<id>/totals/<column key>`.
    return withSemanticsId(
      '$_gridId/totals',
      GridFooter.cells(
        key: const Key('report-totals'),
        child: _frozenRow(
          context: context,
          firstWidth: widths.isEmpty ? 0 : widths.first,
          height: DsGridSize.of(context).footer,
          scrolls: scrolls,
          background: grid.headerColor,
          keyCells: _keyCount,
          cells: [
            for (var i = 0; i < columns.length; i++)
              withSemanticsId(
                '$_gridId/totals/${columns[i].key}',
                Container(
                  width: widths[i],
                  alignment: columns[i].type.isNumeric
                      ? Alignment.centerRight
                      : Alignment.centerLeft,
                  padding: DsGrid.cellPadding,
                  // The theme's vertical rule, as in the rows.
                  foregroundDecoration: grid.cellForeground(
                    rule: i > 0 && !(scrolls && i == 1),
                  ),
                  child: Text(
                    i == 0 && widget.result.totals[columns[i].key] == null
                        ? _totalLabel
                        : _text(
                            columns[i],
                            widget.result.totals[columns[i].key],
                          ),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    textAlign: columns[i].type.isNumeric
                        ? TextAlign.right
                        : TextAlign.left,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// The sorted column's label with its ↑ / ↓ on the same line, right after the
/// last word, so that a right-aligned two-line label («Сальдо на кінець, Дт»)
/// gets the arrow at the right end of its second line, not at the left edge
/// next to the neighbouring column. A label that does not fit even without the
/// arrow is cut with «…», and the arrow stays visible after it. With several
/// keys, the key's number is shown by the arrow ([GridSortArrow.rank]).
class _SortedLabel extends StatelessWidget {
  const _SortedLabel({
    required this.label,
    required this.ascending,
    required this.arrowKey,
    this.rank,
    required this.numeric,
    required this.maxLines,
    required this.style,
  });

  static const _arrowSize = DsGrid.sortArrowSize;

  final String label;
  final bool ascending;

  /// The sort key number shown by the arrow ([GridSortArrow.rank]).
  final int? rank;
  final Key arrowKey;
  final bool numeric;
  final int maxLines;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    // The key number sits in the cell padding, right of the arrow, so the label
    // is laid out as it would be without it.
    final arrow = GridSortArrow(
      key: arrowKey,
      ascending: ascending,
      rank: rank,
    );
    final align = numeric ? TextAlign.right : TextAlign.left;
    return LayoutBuilder(
      builder: (context, box) {
        // The no-break space glues the arrow to the last word.
        final span = TextSpan(
          children: [
            TextSpan(text: '$label\u00A0'),
            WidgetSpan(alignment: PlaceholderAlignment.middle, child: arrow),
          ],
        );
        if (_fits(context, box.maxWidth)) {
          return Text.rich(
            span,
            maxLines: maxLines,
            textAlign: align,
            style: style,
            // The text fits ([_fits]), so there is nothing to cut, and the key
            // number beside the arrow sits in the cell padding; a clipping
            // paragraph would cut it at its right edge (seen live in a two-line
            // label).
            overflow: TextOverflow.visible,
          );
        }
        return Row(
          mainAxisAlignment: numeric
              ? MainAxisAlignment.end
              : MainAxisAlignment.start,
          children: [
            Flexible(
              child: Text(
                label,
                maxLines: maxLines,
                overflow: TextOverflow.ellipsis,
                textAlign: align,
                style: style,
              ),
            ),
            const SizedBox(width: DsGrid.sortArrowGap),
            arrow,
          ],
        );
      },
    );
  }

  /// Whether the label with the arrow after it fits [width] in [maxLines].
  bool _fits(BuildContext context, double width) {
    if (!width.isFinite) return true;
    final scaler = MediaQuery.textScalerOf(context);
    // RichText scales the arrow of a WidgetSpan together with the text.
    final arrow = scaler.scale(_arrowSize);
    final painter =
        TextPainter(
          text: TextSpan(
            style: DefaultTextStyle.of(context).style.merge(style),
            children: [
              TextSpan(text: '$label\u00A0'),
              const WidgetSpan(child: SizedBox.shrink()),
            ],
          ),
          textDirection: Directionality.of(context),
          textScaler: scaler,
          maxLines: maxLines,
        )..setPlaceholderDimensions([
          PlaceholderDimensions(
            size: Size(arrow, arrow),
            alignment: PlaceholderAlignment.middle,
          ),
        ]);
    painter.layout(maxWidth: width);
    final fits = !painter.didExceedMaxLines;
    painter.dispose();
    return fits;
  }
}
