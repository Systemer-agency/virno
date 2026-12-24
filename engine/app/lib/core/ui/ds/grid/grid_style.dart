import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';

import '../../../theme/app_theme.dart' show AccountingColors, AppTheme;
import '../tokens/ds_colors.dart';
import '../tokens/ds_shape.dart';
import '../tokens/ds_tokens.dart';
import '../tokens/ds_tone.dart';
import 'grid_footer/grid_footer.dart';

/// The look of every grid in the client: the single source of truth for the
/// four grid engines (`DenseTable` for lists, journals and panels;
/// `ReportTable` for reports; `TableSectionGrid` for the tabular sections of
/// documents; `MatrixGrid` for a table part shown as a matrix, such as the
/// timesheet) and for the small tables of `simple_table/` and `key_value_list/`
/// («Таблиці»).
///
/// Each engine keeps its own behaviour (keys, sorting, editing), while sizes,
/// colours, text styles and the lines a theme paints (vertical rules, lined
/// rows, the selection bar, the rule above the totals:
/// `GridStyle.rowBackground` and related) come from here, so a header, a row, a
/// selection or a totals line looks the same in every grid.
abstract final class DsGrid {
  /// Height of a row of every grid.
  static const double rowHeight = DsSize.gridRow;

  /// The largest share of a [SimpleTable]'s width that a content-sized column
  /// (`IntrinsicColumnWidth`) may take when the table also has a flexible
  /// column. A long value then wraps instead of squeezing the flexible column
  /// (the name of an indicator) to one letter per line.
  static const double intrinsicColumnMaxShare = 0.3;

  /// Height of a header row whose labels fit on one line.
  static const double headerHeight = DsSize.gridHeader;

  /// Minimum width of a plain text column (`ColumnRole.text`: a comment, an
  /// organization): its share of the remaining width never squeezes it to a few
  /// letters. A column that identifies a row keeps [readableName] instead.
  static const double textColumnMinWidth = 80;

  /// The text that a column identifying a row (`ColumnRole.name`: the
  /// individual, item or counterparty of the row) shows in full however little
  /// room it has, when its values are that long: a person's full name, the
  /// longest name an accountant identifies a row by. It is a text measured in
  /// the cell font, not a width in pixels.
  static const readableName = 'Коваленко Олександр Володимирович';

  /// Width of a mark column (`ColumnRole.mark`): one control plus the cell
  /// padding. It is also the minimum width a dragged column edge leaves.
  static const double markColumnWidth = DsSize.control + 2 * cellPaddingX;

  /// Upper tier of a two-tier header: the group label over its columns.
  static const double groupHeaderHeight = DsSize.gridRow - DsSpace.sm;

  /// Height of a totals footer ([GridFooter]).
  static const double footerHeight = DsSize.gridRow + DsSpace.xs;

  /// Horizontal padding of every cell, header cell and footer.
  static const double cellPaddingX = DsSpace.md;

  /// Vertical padding of a header cell (room for a second line).
  static const double headerPaddingY = DsSpace.xs;

  /// Padding of a body or header cell.
  static const cellPadding = EdgeInsets.symmetric(horizontal: cellPaddingX);

  /// Padding of a header cell that may wrap.
  static const headerPadding = EdgeInsets.symmetric(
    horizontal: cellPaddingX,
    vertical: headerPaddingY,
  );

  /// Column of row numbers («№») of a document table.
  static const double rowNumberWidth = DsSize.control + DsSpace.lg;

  /// Width of the frame around the current cell.
  static const double cursorWidth = 1.5;

  /// Width of the bar along the left edge of the selected row in a focused grid
  /// (`GridStyle.rowForeground`). It is painted over the row and takes no room.
  static const double selectionBarWidth = 3;

  /// Width of a painted rule of a theme: a vertical rule between columns
  /// (`DsShape.gridColumnRules`), the line under a row
  /// (`DsShape.gridRowRules`), each line of a doubled footer rule.
  static const double ruleWidth = 1;

  /// Width of the thick rule above a totals footer
  /// (`GridFooterRule.thick`), painted over the footer's own line.
  static const double footerRuleThick = 2;

  /// Gap between the two lines of a doubled rule above a totals footer
  /// (`GridFooterRule.doubled`).
  static const double footerRuleGap = 2;

  /// The ↑ / ↓ of the sorted column.
  static const double sortArrowSize = DsSize.iconSm - DsSpace.xxs;

  /// Gap between a label and its sort arrow.
  static const double sortArrowGap = DsSpace.xxs;

  /// How far a sort key number (1, 2, 3 beside the arrow in a table sorted by
  /// several columns, `GridSortArrow.rank`) overlaps the box of the arrow. The
  /// rest of the digit sits in the cell padding, so the number never moves or
  /// cuts a label.
  static const double sortRankOverlap = DsSpace.xxs;

  /// How far the number of a sort key is raised above the arrow's top:
  /// it reads as an index, not as a part of the label.
  static const double sortRankRaise = DsSpace.xxs;

  /// Indentation of one level of a tree (reports, statements).
  static const double treeIndent = DsSpace.xl;

  /// Expand / collapse toggle of a tree row.
  static const double treeToggleSize = DsSize.iconSm;

  /// Draggable right edge of a header cell (column resizing).
  static const double resizeHandleWidth = DsSpace.sm;

  /// Rows of height an empty grid keeps for its empty state when it is
  /// sized by its rows (`DenseTable.maxVisibleRows`).
  static const int emptyStateRows = 2;

  /// Most lines of a column label in a one-tier header (reports).
  static const int headerMaxLines = 2;

  /// The width within which a column label is expected to fit in
  /// [headerMaxLines] lines. A longer label is too long for a column: the model
  /// gives a short label and puts the full name or the norm in the column hint
  /// («Таблиці»). Such a label is still not cut: its column grows to fit it.
  static const double labelColumnMaxWidth = 200;

  /// The peak strength of a row's «just changed» mark
  /// (`GridStyle.markedRowColor`): the theme accent over the row's own fill.
  /// Over the selection it reads as a deeper selection that fades back to the
  /// usual one, over a plain row as an accent tint. The share used for a find
  /// match (`DsFind.matchOpacity`) would be lost on the selection, so this is a
  /// little higher.
  static const double markOpacity = 0.3;

  /// The opacity of the fill over a selected cell range
  /// (`GridStyle.rangeColor`, `core/ui/table_selection/`). It is see-through,
  /// so stripes, report row colours and the cursor frame stay visible under it,
  /// as in a spreadsheet.
  static const double rangeOpacity = 0.16;

  /// The same fill while the table does not have the keyboard: paler, because
  /// the range is kept but inactive.
  static const double rangeOpacityUnfocused = 0.08;

  /// How strong the fill of the selected row is while the grid does not have the
  /// keyboard, against the fill of a grid that has it.
  static const double selectionUnfocused = 0.55;

  /// Space under the rows of a grid wider than its window for the horizontal
  /// scroll thumb, so that it covers no row.
  static const double thumbPlace = DsSpace.lg;

  /// Height of a grid that shows [rows] rows under its header, plus the
  /// footer when there is one: what `DenseTable.maxVisibleRows` lays out.
  static double heightFor(int rows, {bool footer = false}) =>
      headerHeight + rowHeight * rows + (footer ? footerHeight : 0);
}

/// Conditional formatting of a report cell (`ReportCellStyle` of the server):
/// red for negative, bold, a highlighted background, muted, good (green),
/// warning (orange).
enum GridCellLook { negative, bold, highlight, muted, good, warning }

/// Colours and text styles of grids, resolved against the theme.
@immutable
class GridStyle {
  const GridStyle(
    this.scheme, [
    this.colors = DsColors.virno,
    this.shape = DsShape.virno,
  ]);

  factory GridStyle.of(BuildContext context) => GridStyle(
    Theme.of(context).colorScheme,
    DsColors.of(context),
    DsShape.of(context),
  );

  final ColorScheme scheme;

  /// Roles of the theme beyond the scheme (`DsColors`).
  final DsColors colors;

  /// The shape settings of the theme: stripes, the selection bar (`DsShape`).
  final DsShape shape;

  /// Background of the header row and of the totals footer.
  Color get headerColor => scheme.gridHeader;

  /// Line between header, rows and footer; frame of a column group.
  BorderSide get divider => BorderSide(color: scheme.outlineVariant);

  /// Header row: its colour and the line under it.
  BoxDecoration get headerDecoration => BoxDecoration(
    color: headerColor,
    border: Border(bottom: divider),
  );

  /// Text of a header cell; the sorted column is bolder.
  TextStyle headerText({bool sorted = false}) => TextStyle(
    fontSize: DsFontSize.caption,
    fontWeight: sorted ? FontWeight.w800 : FontWeight.w600,
    color: colors.gridHeaderText,
  );

  /// Text of a row marked for deletion (a document, a catalog item, a
  /// contract): struck through and muted, the same in every list.
  TextStyle get deletedRowText => TextStyle(
    decoration: TextDecoration.lineThrough,
    color: colors.deletedRowText,
  );

  /// Account of the debit side (Дт) of an entry.
  TextStyle get debitText => TextStyle(color: colors.debit);

  /// Account of the credit side (Кт) of an entry.
  TextStyle get creditText => TextStyle(color: colors.credit);

  /// The background of a row: the selection, else a stripe on odd rows (in a
  /// theme with stripes, `DsShape.gridStripes`), else the sheet: a row is paper
  /// on whatever page the grid lies. [position] is the displayed
  /// position, so stripes follow the screen, not the data. [focused] tells
  /// whether the grid has keyboard focus.
  Color rowColor(int position, {bool selected = false, bool focused = true}) =>
      selected
      ? selectionColor(focused: focused)
      : (position.isOdd && shape.gridStripes
            ? colors.gridStripe
            : scheme.surface);

  /// The x of the edges between the columns of [widths] laid out from 0:
  /// where a grid paints its vertical rules ([rowBackground],
  /// [headerForeground], [footerForeground]). The outer edges are not
  /// there.
  static List<double> columnEdges(Iterable<double> widths) {
    final out = <double>[];
    var x = 0.0;
    for (final w in widths) {
      if (x > 0) out.add(x);
      x += w;
    }
    return out;
  }

  /// What is painted under the cells of a row (`decoration` of the row's
  /// `Container`, taking no room in the layout): its fill [color] (from
  /// [rowColor], or a group or totals colour of a report), the theme's vertical
  /// rules at [columns] (x positions in the row, `DsShape.gridColumnRules`) and
  /// the line under the row (`DsShape.gridRowRules`). Painting under the cells
  /// puts the frame of the current cell over a rule and lets a cell with its
  /// own fill cover it, as in a spreadsheet.
  ///
  /// The four grid engines (`DenseTable`, `ReportTable`, `TableSectionGrid`,
  /// `MatrixGrid`) paint their rows with it, so a theme's lines are the same in
  /// every grid. A row always gets a decoration (never `null`), so the shape of
  /// its subtree does not depend on the theme or the selection.
  Decoration rowBackground({Color? color, List<double> columns = const []}) =>
      GridPaint(
        fill: color,
        rules: shape.gridColumnRules ? columns : const [],
        ruleColor: _ruleColor,
        underline: shape.gridRowRules ? _ruleColor : null,
      );

  /// What is painted over a row (`foregroundDecoration`, taking no room in the
  /// layout): the selected row of a focused grid has a bar in the focus colour
  /// along its left edge, because the fill alone is too faint a mark (WCAG
  /// 1.4.11). A row without the mark gets an empty decoration, never `null`: a
  /// `Container` wraps its child in a `DecoratedBox` only while it has a
  /// decoration, and a row whose subtree moved when it was selected would lose
  /// the state of its cells in the middle of a click (a double click, an inline
  /// list).
  Decoration rowForeground({bool selected = false, bool focused = true}) =>
      GridPaint(
        bar: selected && focused && shape.gridSelectionBar
            ? colors.focusRing
            : null,
      );

  /// What is painted over a header (`foregroundDecoration`): the theme's
  /// vertical rules at [columns] (x positions in the header). They go over the
  /// labels, since a header has no cursor frame that a rule could cover.
  Decoration headerForeground({List<double> columns = const []}) => GridPaint(
    rules: shape.gridColumnRules ? columns : const [],
    ruleColor: _ruleColor,
  );

  /// What is painted over one header or footer cell (`foregroundDecoration`)
  /// where cells are laid out one by one rather than as a row of known widths
  /// (the label tier under a report group, a frozen first column): the theme's
  /// vertical rule along the left edge of the cell, when [rule] is set.
  Decoration cellForeground({bool rule = true}) =>
      headerForeground(columns: rule ? const [0] : const []);

  /// What is painted over a totals footer (`foregroundDecoration`): the theme's
  /// rule above it (`DsShape.gridFooterRule`), which is a thick or double
  /// `primary` line over the footer's own thin line (a `single` rule is that
  /// line alone), and the theme's vertical rules at [columns].
  Decoration footerForeground({List<double> columns = const []}) => GridPaint(
    rules: shape.gridColumnRules ? columns : const [],
    ruleColor: _ruleColor,
    overline: shape.gridFooterRule,
    overlineColor: scheme.primary,
  );

  /// The colour of the painted rules, the same as the grid's own lines.
  Color get _ruleColor => scheme.outlineVariant;

  /// The single selection colour of all grids: the selected row of a list or
  /// document table, the current cell of a report. Paler when the grid does not
  /// have the focus, still the same hue, so the row stays the row the user
  /// left.
  Color selectionColor({required bool focused}) => focused
      ? scheme.gridSelection
      : Color.alphaBlend(
          scheme.gridSelection.withValues(alpha: DsGrid.selectionUnfocused),
          scheme.surface,
        );

  /// The «just changed» mark of a row at [level] (1 at its peak, 0 gone): the
  /// theme accent ([DsGrid.markOpacity]). A row that was saved, posted or
  /// created in its form shows it for a moment when the user returns to the
  /// list (`DenseTable.reveal`).
  Color markColor(double level) => scheme.primary.withValues(
    alpha: DsGrid.markOpacity * level.clamp(0.0, 1.0),
  );

  /// The fill of a row under the «just changed» mark at [level]: the mark laid
  /// over the row's own [fill] (the selection, a stripe or none), so the cell
  /// text stays above it.
  Color? markedRowColor(Color? fill, double level) {
    if (level <= 0) return fill;
    final mark = markColor(level);
    return fill == null ? mark : Color.alphaBlend(mark, fill);
  }

  /// The fill painted over the cells of a selected range of any grid
  /// (`TableRangeMark`): the accent of the theme, see-through
  /// ([DsGrid.rangeOpacity]); paler while the grid does not have the
  /// keyboard.
  Color rangeColor({required bool focused}) => scheme.primary.withValues(
    alpha: focused ? DsGrid.rangeOpacity : DsGrid.rangeOpacityUnfocused,
  );

  /// Group row of a report (a parent of a tree).
  Color get groupRowColor => scheme.surfaceContainerHigh;

  /// Totals and balance rows of a report inside the body.
  Color get totalRowColor => scheme.secondaryContainer;

  /// Frame of a cell: the current cell (cursor) is outlined, a cell with
  /// an error is red; other cells keep a transparent frame so that the text
  /// does not move when the cursor arrives.
  Border cellBorder({bool cursor = false, bool error = false}) => Border.all(
    color: error
        ? scheme.error
        : (cursor ? colors.focusRing : Colors.transparent),
    width: cursor ? DsGrid.cursorWidth : 1,
  );

  /// Totals footer: header colour, a stronger line above.
  BoxDecoration get footerDecoration => BoxDecoration(
    color: headerColor,
    border: Border(top: BorderSide(color: scheme.outline)),
  );

  /// Text of a totals footer and of totals rows.
  TextStyle get totalText => const TextStyle(
    fontWeight: FontWeight.w600,
    fontFeatures: AppTheme.tabularFigures,
  );

  /// Row number («№») of a document table.
  TextStyle get rowNumberText =>
      TextStyle(fontSize: DsFontSize.caption, color: scheme.onSurfaceVariant);

  /// Text of a body cell.
  TextStyle cellText({bool numeric = false, bool emphasis = false}) =>
      TextStyle(
        fontWeight: emphasis ? FontWeight.w600 : null,
        fontFeatures: numeric ? AppTheme.tabularFigures : null,
      );

  /// Text of a cell with conditional formatting ([GridCellLook]): the
  /// colour of a tone that reads in the light and the dark theme.
  TextStyle lookText(GridCellLook look) => switch (look) {
    GridCellLook.negative => TextStyle(
      color: scheme.toneColor(StatusTone.error),
    ),
    GridCellLook.good => TextStyle(color: scheme.toneColor(StatusTone.success)),
    GridCellLook.warning => TextStyle(
      color: scheme.toneColor(StatusTone.warning),
    ),
    GridCellLook.muted => TextStyle(color: scheme.onSurfaceVariant),
    GridCellLook.bold => const TextStyle(fontWeight: FontWeight.w600),
    GridCellLook.highlight => TextStyle(
      color: scheme.onToneContainer(StatusTone.warning),
    ),
  };

  /// The background of a formatted cell; `null` keeps the row's own.
  Color? lookBackground(GridCellLook look) => look == GridCellLook.highlight
      ? scheme.toneContainer(StatusTone.warning)
      : null;

  /// The number of lines (1 or 2) the header needs so that none of [labels] is
  /// cut, given the column [widths]. The header grows to the two-line height of
  /// [headerHeightOf] only when a label does not fit on one line. Room for the
  /// sort arrow is always reserved, so sorting never changes the height.
  static int headerLines(
    BuildContext context,
    List<String> labels,
    List<double> widths,
  ) {
    final style = DefaultTextStyle.of(context).style
        .merge(GridStyle.of(context).headerText(sorted: true));
    final scaler = MediaQuery.textScalerOf(context);
    final direction = Directionality.of(context);
    for (var i = 0; i < labels.length && i < widths.length; i++) {
      final room =
          widths[i] -
          2 * DsGrid.cellPaddingX -
          DsGrid.sortArrowSize -
          DsGrid.sortArrowGap;
      if (labels[i].isEmpty) continue;
      final painter = TextPainter(
        text: TextSpan(text: labels[i], style: style),
        textDirection: direction,
        textScaler: scaler,
        maxLines: 1,
      )..layout(maxWidth: room < 0 ? 0 : room);
      final cut = painter.didExceedMaxLines;
      painter.dispose();
      if (cut) return 2;
    }
    return 1;
  }

  /// The minimum width of a body cell that keeps each of [texts] whole on one
  /// line: the width of the widest one in the cell text style ([cellText];
  /// [numeric] gives tabular figures, [emphasis] bold), plus the cell padding
  /// and the frame of the current cell. A column whose values must never be cut
  /// (the amounts of «Пов'язані документи», such as «оплачено 1 200 000,00 з
  /// 1 200 000,00»; a measured `ColumnRole`) uses it as its width. 0 if there
  /// are no texts.
  static double cellWidth(
    BuildContext context,
    Iterable<String> texts, {
    bool numeric = false,
    bool emphasis = false,
  }) {
    final style = DefaultTextStyle.of(context).style.merge(
      GridStyle.of(context).cellText(numeric: numeric, emphasis: emphasis),
    );
    final scaler = MediaQuery.textScalerOf(context);
    final direction = Directionality.of(context);
    var widest = 0.0;
    for (final text in texts.toSet()) {
      if (text.isEmpty) continue;
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: direction,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      if (painter.width > widest) widest = painter.width;
      painter.dispose();
    }
    // The frame of the current cell ([cellBorder]) is drawn inside the cell.
    return widest == 0
        ? 0
        : (widest + 2 * DsGrid.cellPaddingX + 2 * DsGrid.cursorWidth)
              .ceilToDouble();
  }

  /// The minimum width of a header cell that shows [label] whole in
  /// [DsGrid.headerMaxLines] lines without breaking a word: the narrowest split
  /// of its words into two lines, plus the cell padding and room for the sort
  /// arrow (so sorting never cuts it). A single word keeps its own width. With
  /// [oneLine], it is the width of the label on one line ([widenToLabels]).
  /// This implements the design-system rule «Підпис колонки видно цілим»
  /// («Таблиці»): grids widen a column to this width, up to
  /// [DsGrid.labelColumnMaxWidth].
  static double labelWidth(
    BuildContext context,
    String label, {
    bool oneLine = false,
  }) {
    final words = label.trim().split(RegExp(r'\s+'));
    if (words.isEmpty || words.first.isEmpty) return 0;
    final style = DefaultTextStyle.of(context).style
        .merge(GridStyle.of(context).headerText(sorted: true));
    final scaler = MediaQuery.textScalerOf(context);
    final direction = Directionality.of(context);
    double measure(String text) {
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: direction,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      final w = painter.width;
      painter.dispose();
      return w;
    }

    final whole = measure(words.join(' '));
    var best = whole;
    for (var k = 1; !oneLine && k < words.length; k++) {
      final first = measure(words.sublist(0, k).join(' '));
      if (first >= best) break;
      final second = measure(words.sublist(k).join(' '));
      final w = first > second ? first : second;
      if (w < best) best = w;
    }
    // The split above is the best possible, but the label breaks its lines
    // itself, greedily, and may need a third line at that width (as «Частка
    // оподатковуваних операцій, за якою нараховано ПЗ, %» would), so the width
    // grows until the drawn label wraps to two lines.
    if (!oneLine && best < whole) {
      bool fits(double w) {
        final painter = TextPainter(
          text: TextSpan(text: label, style: style),
          textDirection: direction,
          textScaler: scaler,
          maxLines: DsGrid.headerMaxLines,
        )..layout(maxWidth: w + 1);
        final cut = painter.didExceedMaxLines;
        painter.dispose();
        return !cut;
      }

      while (best < whole && !fits(best)) {
        best += 4;
      }
    }
    // One pixel for the rounding of the glyphs.
    return (best +
            2 * DsGrid.cellPaddingX +
            DsGrid.sortArrowSize +
            DsGrid.sortArrowGap +
            1)
        .ceilToDouble();
  }

  /// Height of a header row with [lines] label lines: the lines in the actual
  /// header text (its font and text scale) plus the cell padding, at least
  /// [DsGrid.headerHeight]. It is measured rather than fixed, since a constant
  /// two-line height would cut the second line of «Сума доходу, / грн» in half.
  static double headerHeightOf(BuildContext context, int lines) {
    if (lines <= 1) return DsGrid.headerHeight;
    final style = DefaultTextStyle.of(context).style
        .merge(GridStyle.of(context).headerText(sorted: true));
    final painter = TextPainter(
      text: TextSpan(text: 'Ag\nAg', style: style),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    )..layout();
    final line = painter.height / 2;
    painter.dispose();
    final h = (line * lines + 2 * DsGrid.headerPaddingY).ceilToDouble();
    return h < DsGrid.headerHeight ? DsGrid.headerHeight : h;
  }
}

/// What a theme paints on a part of a grid (a row, header, cell or footer)
/// without taking room in the layout ([padding] is zero): its [fill], vertical
/// [rules] between columns, a line under it ([underline]), a bar along its left
/// edge ([bar]) and the rule above a totals footer ([overline]). Only
/// [GridStyle] creates one; the engines never build their own.
@immutable
class GridPaint extends Decoration {
  const GridPaint({
    this.fill,
    this.rules = const [],
    this.ruleColor,
    this.underline,
    this.bar,
    this.overline,
    this.overlineColor,
  });

  /// The fill colour of the whole part, or `null` for none.
  final Color? fill;

  /// The x of each vertical rule (its [DsGrid.ruleWidth] starts there),
  /// painted in [ruleColor] over the full height.
  final List<double> rules;
  final Color? ruleColor;

  /// The colour of a line along the bottom edge, or `null` for none.
  final Color? underline;

  /// The colour of a [DsGrid.selectionBarWidth] bar along the left edge, or
  /// `null` for none.
  final Color? bar;

  /// The rule along the top edge, drawn in [overlineColor]. Nothing is drawn
  /// for `null` or [GridFooterRule.single] (the footer's own line already is
  /// that rule).
  final GridFooterRule? overline;
  final Color? overlineColor;

  /// The lines painted on a part of [size], in painting order: the vertical
  /// rules, the line under it, the rule above it, the bar. A rule outside the
  /// part is left out.
  List<(Rect, Color)> strokes(Size size) => [
    if (ruleColor case final c?)
      for (final x in rules)
        if (x >= 0 && x < size.width)
          (Rect.fromLTWH(x, 0, DsGrid.ruleWidth, size.height), c),
    if (underline case final c?)
      (
        Rect.fromLTWH(
          0,
          size.height - DsGrid.ruleWidth,
          size.width,
          DsGrid.ruleWidth,
        ),
        c,
      ),
    if (overlineColor case final c?)
      ...switch (overline) {
        null || GridFooterRule.single => const <(Rect, Color)>[],
        GridFooterRule.thick => [
          (Rect.fromLTWH(0, 0, size.width, DsGrid.footerRuleThick), c),
        ],
        GridFooterRule.doubled => [
          (Rect.fromLTWH(0, 0, size.width, DsGrid.ruleWidth), c),
          (
            Rect.fromLTWH(
              0,
              DsGrid.ruleWidth + DsGrid.footerRuleGap,
              size.width,
              DsGrid.ruleWidth,
            ),
            c,
          ),
        ],
      },
    if (bar case final c?)
      (Rect.fromLTWH(0, 0, DsGrid.selectionBarWidth, size.height), c),
  ];

  @override
  BoxPainter createBoxPainter([VoidCallback? onChanged]) =>
      _GridPaintPainter(this);

  @override
  bool operator ==(Object other) =>
      other is GridPaint &&
      other.fill == fill &&
      listEquals(other.rules, rules) &&
      other.ruleColor == ruleColor &&
      other.underline == underline &&
      other.bar == bar &&
      other.overline == overline &&
      other.overlineColor == overlineColor;

  @override
  int get hashCode => Object.hash(
    fill,
    Object.hashAll(rules),
    ruleColor,
    underline,
    bar,
    overline,
    overlineColor,
  );
}

class _GridPaintPainter extends BoxPainter {
  _GridPaintPainter(this.decoration);

  final GridPaint decoration;

  @override
  void paint(Canvas canvas, Offset offset, ImageConfiguration configuration) {
    final size = configuration.size;
    if (size == null) return;
    final paint = Paint();
    if (decoration.fill case final fill?) {
      canvas.drawRect(offset & size, paint..color = fill);
    }
    for (final (rect, color) in decoration.strokes(size)) {
      canvas.drawRect(rect.shift(offset), paint..color = color);
    }
  }
}
