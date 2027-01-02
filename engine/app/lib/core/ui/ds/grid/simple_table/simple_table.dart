import 'package:material_ui/material_ui.dart';

import '../../semantics_id.dart';
import '../../tokens/ds_density.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../grid_style.dart';

/// Column of a [SimpleTable].
class SimpleColumn {
  const SimpleColumn(
    this.label, {
    this.width = const FlexColumnWidth(),
    this.numeric = false,
    this.id,
  });

  /// The name of the column in the semantics tree: in a table with a
  /// [SimpleTable.semanticsId], its cell in row `r` is `grid:<table>/<r>/<id>`.
  /// If `null`, the cells of the column have no identifier.
  final String? id;

  /// Header text; if every label is empty, the table has no header row.
  final String label;

  /// Width of the column: `FlexColumnWidth` (default), `FixedColumnWidth`,
  /// `IntrinsicColumnWidth`.
  final TableColumnWidth width;

  /// Right-aligned with tabular figures (amounts, quantities).
  final bool numeric;
}

/// Small static table inside a scrolling page or a card: lines of a
/// statement, values of a tax form, the entries of a setup summary. It
/// takes the height of its rows (no own scrolling, no selection) and looks
/// like the dense grids: same header, cell paddings, stripes and lines
/// ([GridStyle]). Rows taller than one line (wrapped text, a field in a
/// cell) grow; a row is never lower than [DsGridSize.row].
///
/// For data that is browsed with the keyboard use `DenseTable`.
class SimpleTable extends StatelessWidget {
  const SimpleTable({
    super.key,
    required this.columns,
    required this.rows,
    this.selectable = false,
    this.semanticsId,
  });

  /// The name of the table in the semantics tree: the table is
  /// `grid:<semanticsId>`, and the cell of row `r` (from 0) in a column with a
  /// [SimpleColumn.id] is `grid:<semanticsId>/<r>/<column>`. `null` means no
  /// identifiers.
  final String? semanticsId;

  final List<SimpleColumn> columns;

  /// Cells, one per column: [SimpleCell] for text, any widget otherwise.
  final List<List<Widget>> rows;

  /// Text of [SimpleCell]s can be selected and copied (codes, XML values).
  final bool selectable;

  @override
  Widget build(BuildContext context) {
    final style = GridStyle.of(context);
    final header = columns.any((c) => c.label.isNotEmpty);
    Widget cell(Widget child, int column, {bool isHeader = false}) {
      final numeric = columns[column].numeric;
      return _SimpleCellScope(
        numeric: numeric,
        header: isHeader,
        selectable: selectable && !isHeader,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            minHeight: isHeader
                ? DsGridSize.of(context).header
                : DsGridSize.of(context).row,
          ),
          child: Padding(
            padding: DsGrid.headerPadding,
            child: Align(
              alignment: numeric ? Alignment.centerRight : Alignment.centerLeft,
              widthFactor: 1,
              child: child,
            ),
          ),
        ),
      );
    }

    // A content-sized column never takes the room of a flexible column
    // (DsGrid.intrinsicColumnMaxShare); without a flexible column (a table in a
    // horizontal scroll) the content alone decides.
    final flexible = columns.any((c) => c.width is FlexColumnWidth);
    TableColumnWidth widthOf(SimpleColumn c) =>
        flexible && c.width is IntrinsicColumnWidth
        ? MinColumnWidth(
            c.width,
            const FractionColumnWidth(DsGrid.intrinsicColumnMaxShare),
          )
        : c.width;
    final grid = semanticsId;
    // `grid:<id>/<r>/<column>` of the cell [child] of row [r].
    Widget identified(Widget child, int r, int column) =>
        withSemanticsId(switch ((grid, columns[column].id)) {
          (final grid?, final id?) => 'grid:$grid/$r/$id',
          _ => null,
        }, child);
    final table = Table(
      columnWidths: {
        for (var i = 0; i < columns.length; i++) i: widthOf(columns[i]),
      },
      // Like the dense grids: a line under the header, stripes between rows.
      defaultVerticalAlignment: TableCellVerticalAlignment.middle,
      children: [
        if (header)
          TableRow(
            decoration: style.headerDecoration,
            children: [
              for (var i = 0; i < columns.length; i++)
                cell(SimpleCell(columns[i].label), i, isHeader: true),
            ],
          ),
        for (var r = 0; r < rows.length; r++)
          TableRow(
            decoration: style.rowBackground(color: style.rowColor()),
            children: [
              for (var i = 0; i < columns.length; i++)
                identified(
                  cell(i < rows[r].length ? rows[r][i] : const SizedBox(), i),
                  r,
                  i,
                ),
            ],
          ),
      ],
    );
    // A small sheet with the corners of a field.
    final corners = BorderRadius.circular(DsShape.of(context).radiusControl);
    return withSemanticsId(
      grid == null ? null : 'grid:$grid',
      DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: corners,
          border: Border.fromBorderSide(style.divider),
        ),
        child: ClipRRect(borderRadius: corners, child: table),
      ),
    );
  }
}

class _SimpleCellScope extends InheritedWidget {
  const _SimpleCellScope({
    required this.numeric,
    required this.header,
    required this.selectable,
    required super.child,
  });

  final bool numeric;
  final bool header;
  final bool selectable;

  @override
  bool updateShouldNotify(_SimpleCellScope old) =>
      numeric != old.numeric ||
      header != old.header ||
      selectable != old.selectable;
}

/// Text of a [SimpleTable] cell, aligned and styled by its column (numbers
/// right-aligned with tabular figures, header labels in the header style).
class SimpleCell extends StatelessWidget {
  const SimpleCell(
    this.text, {
    super.key,
    this.indent = 0,
    this.code = false,
    this.emphasis = false,
  });

  final String text;

  /// Tree level: each level shifts the text by [DsGrid.treeIndent] / 2.
  final int indent;

  /// Machine text (a tag of an XML form): monospace caption.
  final bool code;

  /// Totals line or a bold article.
  final bool emphasis;

  @override
  Widget build(BuildContext context) {
    final scope = context
        .dependOnInheritedWidgetOfExactType<_SimpleCellScope>();
    final numeric = scope?.numeric ?? false;
    final grid = GridStyle.of(context);
    final style = scope?.header ?? false
        ? grid.headerText()
        : grid
              .cellText(numeric: numeric, emphasis: emphasis)
              .copyWith(
                fontFamily: code ? DsFont.mono : null,
                fontSize: code ? DsFontSize.caption : null,
              );
    final align = numeric ? TextAlign.right : TextAlign.left;
    // A selectable cell reports its text like a plain one does, hence the
    // label: without it, the cell is a read-only text field in the semantics
    // tree, which the browser shows as empty (the values of a tax form would
    // read '' at their addresses, and a screen reader would announce nothing).
    final Widget text = scope?.selectable ?? false
        ? SelectableText(
            this.text,
            textAlign: align,
            style: style,
            semanticsLabel: this.text,
          )
        : Text(this.text, textAlign: align, style: style);
    if (indent <= 0) return text;
    return Padding(
      padding: EdgeInsets.only(left: DsGrid.treeIndent / 2 * indent),
      child: text,
    );
  }
}
