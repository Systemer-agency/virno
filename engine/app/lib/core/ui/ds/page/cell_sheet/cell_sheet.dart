import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_ground.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';

/// Equal cells side by side, parted by even lines: the months of a year, the
/// periods of a report. The cells of a row are as tall as its tallest one and all
/// are equally wide; in an incomplete last row the cells stay in their columns. The
/// grid has no edge of its own: it lies on a tile or in a part of one. Things to
/// press that stand on the page by themselves are small tiles ([CellTiles]).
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

  /// The width of one cell of a grid [width] wide, [gap] between two of them.
  static double cellWidth(
    double width,
    int columns, {
    double gap = DsLine.rule,
  }) => (width - gap * (columns - 1)) / columns;

  /// How many cells at least [min] wide stand side by side in [width], [gap]
  /// between two of them.
  static int fitting(double width, double min, {double gap = DsLine.rule}) =>
      ((width + gap) / (min + gap)).floor();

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

/// Equal small tiles side by side, [gap] between two of them: the actions of a
/// section, what needs attention. As in a [CellGrid], the tiles of a row are of one
/// height, and those of an incomplete last row stay in their columns.
class CellTiles extends StatelessWidget {
  const CellTiles({super.key, required this.columns, required this.children})
    : assert(columns > 0);

  final int columns;
  final List<Widget> children;

  static const double gap = DsSpace.md;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: MainAxisSize.min,
    children: [
      for (var r = 0; r * columns < children.length; r++) ...[
        if (r > 0) const SizedBox(height: gap),
        IntrinsicHeight(child: _row(context, r)),
      ],
    ],
  );

  Widget _row(BuildContext context, int r) {
    final scheme = Theme.of(context).colorScheme;
    final shape = RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      side: DsShape.of(context).tileSide(scheme),
    );
    return Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (var c = 0; c < columns; c++) ...[
          if (c > 0) const SizedBox(width: gap),
          Expanded(
            child: r * columns + c < children.length
                ? DsCard(
                    margin: EdgeInsets.zero,
                    clipBehavior: Clip.antiAlias,
                    shape: shape,
                    // A tile filled by its content (the main action) has no line.
                    borderOnForeground: false,
                    child: children[r * columns + c],
                  )
                : const SizedBox.shrink(),
          ),
        ],
      ],
    );
  }
}
