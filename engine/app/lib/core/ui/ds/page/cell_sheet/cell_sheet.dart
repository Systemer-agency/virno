import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// Equal cells side by side, parted by the even lines of a register: the months
/// of a year, the actions of a section, what needs attention. The cells of a row
/// are as tall as its tallest one and all are equally wide; in an incomplete last
/// row the cells stay in their columns. The grid has no edge of its own: it lies
/// on a sheet ([CellSheet]) or in a part of one.
class CellGrid extends StatelessWidget {
  const CellGrid({
    super.key,
    required this.columns,
    required this.children,
    this.fill = false,
  }) : assert(columns > 0);

  final int columns;
  final List<Widget> children;

  /// Whether the cells share the height given to the grid (the year of a report
  /// beside its name) instead of being as tall as what they hold.
  final bool fill;

  /// The width of one cell of a grid [width] wide.
  static double cellWidth(double width, int columns) =>
      (width - DsLine.rule * (columns - 1)) / columns;

  /// How many cells at least [min] wide stand side by side in [width].
  static int fitting(double width, double min) =>
      ((width + DsLine.rule) / (min + DsLine.rule)).floor();

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: fill ? MainAxisSize.max : MainAxisSize.min,
    children: [
      for (var r = 0; r * columns < children.length; r++) ...[
        if (r > 0) const Divider(height: DsLine.rule, thickness: DsLine.rule),
        if (fill) Expanded(child: _row(r)) else IntrinsicHeight(child: _row(r)),
      ],
    ],
  );

  Widget _row(int r) => Row(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (var c = 0; c < columns; c++) ...[
        if (c > 0)
          const VerticalDivider(width: DsLine.rule, thickness: DsLine.rule),
        Expanded(
          child: r * columns + c < children.length
              ? children[r * columns + c]
              : const SizedBox.shrink(),
        ),
      ],
    ],
  );
}

/// A [CellGrid] on a sheet of its own.
class CellSheet extends StatelessWidget {
  const CellSheet({super.key, required this.columns, required this.children});

  final int columns;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Card(
    margin: EdgeInsets.zero,
    clipBehavior: Clip.antiAlias,
    child: CellGrid(columns: columns, children: children),
  );
}
