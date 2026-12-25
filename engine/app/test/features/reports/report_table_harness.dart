// Drives `ReportTable`, the grid of a report. A cell is addressed by the path
// of its row (`0`, `0/2/1` in a tree) and its column key, or by the position of
// the shown row and the column label. Also covers the two-tier header, the
// frozen first column, the sort arrows, the cell colours and the horizontal
// scroll; [pumpReportTable] pumps a table on its own.
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/grid_sort.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';

class ReportTableHarness extends Harness {
  ReportTableHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ReportTableHarness>(
    'таблиця звіту',
    _isReport,
    ReportTableHarness.new,
  );

  static bool _isReport(Widget w) => w is ReportTable;

  ReportResult get result => widgetAs<ReportTable>().result;

  /// The sort order the table shows (`null` if the rows are as the server gave
  /// them).
  GridSort? get sort => widgetAs<ReportTable>().sort;

  /// The labels of the columns.
  List<String> get columns => [for (final c in result.columns) c.label];

  /// The key of column [label]; a key passed instead of a label is returned
  /// unchanged.
  String columnKey(String label) {
    for (final c in result.columns) {
      if (c.label == label || c.key == label) return c.key;
    }
    throw HarnessFailure(
      '$description: немає колонки «$label». Є: ${shortList(columns)}.',
    );
  }

  static final _cellKey = RegExp(r'^cell-(.+)-([^-]+)$');

  /// The paths of the rows shown, in order.
  List<String> get rowPaths {
    final first = result.columns.isEmpty ? '' : result.columns.first.key;
    final out = <String>[];
    for (final e in descendantsOf(element)) {
      final k = e.widget.key;
      if (k is ValueKey<String>) {
        final m = _cellKey.firstMatch(k.value);
        if (m != null && m.group(2) == first) out.add(m.group(1)!);
      }
    }
    return out;
  }

  /// How many rows are shown.
  int get rowCount => rowPaths.length;

  /// The cell of the row [path] and the column [columnKey].
  GridCellHarness cellAt(String path, String columnKey) =>
      byKey(GridCellHarness.anyKind, Key('cell-$path-$columnKey'));

  /// The cell of the row at [row] (from 0, as shown) and [column] (label or
  /// key).
  GridCellHarness cell(int row, String column) {
    final paths = rowPaths;
    if (row >= paths.length) {
      throw HarnessFailure(
        '$description: немає рядка ${row + 1} (показано ${paths.length}).',
      );
    }
    return cellAt(paths[row], columnKey(column));
  }

  /// The texts of the row at [row], column by column.
  List<String> rowTexts(int row) => [
    for (final c in result.columns) cell(row, c.key).text,
  ];

  /// Whether the cell of the row at [row] and [column] is in the selected
  /// range of the copying.
  bool isInRange(int row, String column) {
    final cellElement = cell(row, column).element;
    var selected = false;
    cellElement.visitAncestorElements((e) {
      final w = e.widget;
      if (w is TableRangeMark) {
        selected = w.selected;
        return false;
      }
      return true;
    });
    return selected;
  }

  /// The header of [column] (label or key).
  WidgetHarness header(String column) =>
      byKey(WidgetHarness.kind, Key('report-header-${columnKey(column)}'));

  /// A click on the header: sorts by the column.
  Future<void> sortBy(String column) => header(column).tap();

  /// Shift+click on the header: the column is added as the next key.
  Future<void> sortByAdding(String column) => header(column).shiftTap();

  /// The sort key number next to the arrow of [column] (1, 2, 3); `null` if
  /// there is none: the table is not sorted by the column, or is sorted by one
  /// column only.
  int? sortRank(String column) =>
      isSortedBy(column) ? sortArrow(column).rank : null;

  /// The ↑ / ↓ of a sorted column.
  bool isSortedBy(String column) =>
      keyed(Key('report-sort-arrow-${columnKey(column)}'))
          .evaluate()
          .isNotEmpty;

  /// Whether a text of the totals row is cut (its first cell says «Разом»).
  bool get areTotalsCut => find
      .descendant(of: totals.root, matching: find.byType(RichText))
      .evaluate()
      .any((e) => (e.renderObject! as RenderParagraph).didExceedMaxLines);

  /// The totals row (`report-totals`).
  WidgetHarness get totals =>
      byKey(WidgetHarness.kind, const Key('report-totals'));

  /// ± of a group row [path].
  Future<void> toggle(String path) =>
      byKey(WidgetHarness.kind, Key('toggle-$path')).tap();

  /// A click on a cell with a drill-down opens it.
  Future<void> drill(int row, String column) => cell(row, column).tap();

  /// Ctrl+F6: «Сортувати за…».
  Future<DrillMenuDialogHarness> openSortMenu() async {
    await keys.sortMenu();
    return screen.byKey(
      DrillMenuDialogHarness.kind,
      const Key('report-sort-menu'),
    );
  }

  // ---- parts: the two-tier header, sort arrows, colours, scroll ----

  /// The header of the column group starting at [start]
  /// (`report-group-<start>`): the group text above the labels.
  WidgetHarness group(int start) =>
      byKey(WidgetHarness.kind, Key('report-group-$start'));

  /// The text of the group starting at [start] (its first `Text`).
  ReportTextHarness groupTitle(int start) =>
      group(start).first(ReportTextHarness.kind);

  /// The label of [column] (label or key) in its header cell: the first
  /// `Text` there.
  ReportTextHarness headerLabel(String column) =>
      header(column).first(ReportTextHarness.kind);

  /// The painted label of [column]: the first `RichText` of its header (with
  /// the arrow of a sorted column inside it).
  WidgetHarness headerParagraph(String column) =>
      header(column).first(WidgetHarness.ofType<RichText>());

  RenderParagraph _headerRender(String column) {
    final r = headerParagraph(column).element.renderObject;
    if (r is RenderParagraph) return r;
    throw HarnessFailure('$description: підпис «$column» не намальовано.');
  }

  /// Whether the label paragraph of [column] clips what is painted beyond its
  /// box (the number of a sort key to the right of the arrow).
  bool headerClipsOverflow(String column) =>
      _headerRender(column).overflow != TextOverflow.visible;

  /// The painted lines of the label of [column], in order (laid out again the
  /// way its paragraph lays it out: the same text, width and lines).
  List<String> headerLabelLines(String column) =>
      _paintedLines(_headerRender(column), column);

  RenderParagraph _cellRender(String path, String key) {
    final r = cellAt(
      path,
      key,
    ).first(WidgetHarness.ofType<RichText>()).element.renderObject;
    if (r is RenderParagraph) return r;
    throw HarnessFailure('$description: клітинку $path/$key не намальовано.');
  }

  /// The painted lines of the text in the cell at row [path] and column [key],
  /// in order.
  List<String> cellTextLines(String path, String key) =>
      _paintedLines(_cellRender(path, key), '$path/$key');

  /// Whether the text of the cell at row [path] and column [key] is cut off
  /// («…»).
  bool cellTextCut(String path, String key) =>
      _cellRender(path, key).didExceedMaxLines;

  List<String> _paintedLines(RenderParagraph p, String what) {
    final painter = TextPainter(
      text: p.text,
      textDirection: p.textDirection,
      textAlign: p.textAlign,
      textScaler: p.textScaler,
      maxLines: p.maxLines,
      ellipsis: p.overflow == TextOverflow.ellipsis ? '\u2026' : null,
    );
    // A placeholder (the sort arrow) takes its painted size.
    final boxes = p.text.toPlainText(includePlaceholders: true).length;
    if (boxes != p.text.toPlainText(includePlaceholders: false).length) {
      throw HarnessFailure(
        '$description: рядки підпису «$what» зі стрілкою не читаються.',
      );
    }
    painter.layout(maxWidth: p.constraints.maxWidth);
    final text = p.text.toPlainText(includePlaceholders: false);
    final lines = <String>[];
    var offset = 0;
    while (offset < text.length) {
      final line = painter.getLineBoundary(TextPosition(offset: offset));
      if (line.end <= offset) break;
      lines.add(text.substring(line.start, line.end));
      offset = line.end;
    }
    painter.dispose();
    return lines;
  }

  /// Whether the label of [column] is cut: more lines than the header has
  /// (an ellipsis «…»).
  bool headerLabelCut(String column) => _headerRender(column).didExceedMaxLines;

  /// Whether a line of the label of [column] ends mid-word (the word does not
  /// fit the column and is broken).
  bool headerLabelBreaksWord(String column) {
    final lines = headerLabelLines(column);
    for (var i = 0; i < lines.length - 1; i++) {
      final end = lines[i];
      final next = lines[i + 1];
      if (end.isEmpty || next.isEmpty) continue;
      final gap =
          RegExp(r'[\s -]$').hasMatch(end) || RegExp(r'^\s').hasMatch(next);
      if (!gap) return true;
    }
    return false;
  }

  /// The full name of [column] its header tooltip shows (the hint of the
  /// column, else its label): the first line of the tooltip.
  String headerTooltip(String column) {
    for (final e in [
      header(column).element,
      ...descendantsOf(header(column).element),
    ]) {
      if (e.widget case final Tooltip t) {
        return (t.message ?? '').split('\n').first;
      }
    }
    return '';
  }

  /// Whether a click on the header of [column] sorts, that is, an `InkWell`
  /// holds its label.
  bool isHeaderClickable(String column) {
    final label = headerLabel(column);
    if (!label.exists) return false;
    return find
        .ancestor(of: label.root, matching: find.byType(InkWell))
        .evaluate()
        .isNotEmpty;
  }

  /// The ↑ / ↓ of the sorted [column] (`report-sort-arrow-<key>`).
  GridSortArrowHarness sortArrow(String column) => byKey(
    GridSortArrowHarness.kind,
    Key('report-sort-arrow-${columnKey(column)}'),
  );

  /// The arrow icon of [column].
  IconData? sortArrowIcon(String column) => sortArrow(column).icon;

  /// The `Text` of the cell of row [path] and column [key].
  ReportTextHarness cellText(String path, String key) =>
      cellAt(path, key).first(ReportTextHarness.kind);

  /// The text decoration of the cell at row [path] and column [key]:
  /// `TextDecoration.underline` on a cell drawn as a link.
  TextDecoration? cellDecoration(String path, String key) =>
      cellText(path, key).ownStyle?.decoration;

  /// Whether the mouse over the cell of row [path] and column [key] shows
  /// the hand: the cell clicks (a drill-down), drawn as a link or not.
  bool cellShowsHand(String path, String key) => find
      .ancestor(
        of: cellAt(path, key).root,
        matching: find.byWidgetPredicate(
          (w) => w is MouseRegion && w.cursor == SystemMouseCursors.click,
        ),
      )
      .evaluate()
      .isNotEmpty;

  /// The fill colour of the cell at row [path] and column [key] (from its
  /// `Container`).
  Color? cellBackground(String path, String key) {
    final box = cellAt(
      path,
      key,
    ).first(WidgetHarness.ofType<Container>()).widgetAs<Container>();
    return (box.decoration as BoxDecoration?)?.color;
  }

  /// The texts of [column] in the rows shown, top to bottom.
  List<String> shownColumn(String column) => [
    for (var i = 0; i < rowCount; i++) cell(i, column).text,
  ];

  /// The vertical position of the row whose [column] shows [text].
  double rowTopOf(String column, String text) {
    for (var i = 0; i < rowCount; i++) {
      final c = cell(i, column);
      if (c.text == text) return c.rect.top;
    }
    throw HarnessFailure(
      '$description: немає рядка з «$text» у «$column». '
      'Є: ${shortList(shownColumn(column))}.',
    );
  }

  /// How many frozen first-column cells are painted (`report-frozen-cell`).
  int get frozenCellCount =>
      keyed(const Key('report-frozen-cell')).evaluate().length;

  /// How many rows paint their key columns at the right edge
  /// (`report-key-cells`).
  int get keyCellsCount =>
      keyed(const Key('report-key-cells')).evaluate().length;

  /// Whether the cell of the row [row] in [column] is one of the key cells
  /// that stay at the right edge while the table scrolls.
  bool isKeyCell(int row, String column) => find
      .ancestor(
        of: cell(row, column).root,
        matching: find.byKey(const Key('report-key-cells')),
      )
      .evaluate()
      .isNotEmpty;

  /// The left edge of the cell in row [row] and [column], measured from the
  /// left edge of the visible part of the table.
  double leftEdgeOf(int row, String column) =>
      cell(row, column).rect.left - rect.left;

  /// The right edge of the cell in row [row] and [column], measured from the
  /// left edge of the visible part of the table; a value above [visibleWidth]
  /// is behind the right edge.
  double rightEdgeOf(int row, String column) =>
      cell(row, column).rect.right - rect.left;

  /// The width of the visible part of the table.
  double get visibleWidth => size.width;

  /// Whether the table scrolls horizontally (its `Scrollbar`).
  bool get scrollsHorizontally => has(WidgetHarness.ofType<Scrollbar>());

  /// Drags the horizontal scroll by [offset].
  Future<void> scrollBy(Offset offset) async {
    await tester.drag(
      firstOf(inside(find.byType(SingleChildScrollView))),
      offset,
    );
    await settle();
  }

  /// Whether the tooltips of the cells and the headers show (the mouse);
  /// in the touch mode they are off.
  bool get tooltipsShown {
    final rows = rowPaths;
    final cell = rows.isEmpty || result.columns.isEmpty
        ? element
        : cellAt(rows.first, result.columns.first.key).element;
    return TooltipVisibility.of(cell);
  }

  /// The messages of every tooltip of the table (headers and cells).
  List<String> get tooltips => [
    for (final e in [element, ...descendantsOf(element)])
      if (e.widget case final Tooltip t) t.message ?? '',
  ];
}

/// Pumps [result] in a bare `ReportTable` on a [width] × 600 window (in the
/// scope of the input mode, as in the app) and returns its harness;
/// [onCellMenu] and [onDrill] work as in the table.
///
/// With [sorting] the table sorts: a click, Shift+click and the Ctrl+F6 menu
/// change its order, which the pump keeps as a page would
/// ([ReportTableHarness.sort] reads it).
Future<ReportTableHarness> pumpReportTable(
  WidgetTester tester,
  ReportResult result, {
  double width = 1200,
  double height = 600,
  ValueChanged<ReportCellRef>? onCellMenu,
  ValueChanged<DrillTarget>? onDrill,
  bool sorting = false,
  bool autofocus = true,
}) async {
  // One set for the life of the table, changed in place, as the pages of the
  // reports hold it.
  final collapsed = <String>{};
  tester.view.physicalSize = Size(width, height);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  GridSort? sort;
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(
        body: StatefulBuilder(
          builder: (context, setState) => ReportTable(
            result: result,
            collapsed: collapsed,
            onToggle: (path) => setState(() {
              if (!collapsed.remove(path)) collapsed.add(path);
            }),
            onDrill: onDrill ?? (_) {},
            onCellMenu: onCellMenu,
            sort: sort,
            onSortChanged: sorting ? (s) => setState(() => sort = s) : null,
            autofocus: autofocus,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(ReportTableHarness.kind);
}

/// Drives the `Text` of a part (a cell, a header label): its rectangle, its own
/// style and whether a click reaches it.
class ReportTextHarness extends Harness {
  ReportTextHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ReportTextHarness>(
    'текст',
    _isText,
    ReportTextHarness.new,
  );

  static bool _isText(Widget w) => w is Text;

  /// The style given to the `Text` itself (not merged with the theme).
  TextStyle? get ownStyle => widgetAs<Text>().style;

  /// The colour of [ownStyle].
  Color? get color => ownStyle?.color;
}
