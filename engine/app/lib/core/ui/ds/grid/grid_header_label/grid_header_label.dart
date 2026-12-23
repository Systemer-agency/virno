import 'package:material_ui/material_ui.dart';

import '../grid_sort_arrow/grid_sort_arrow.dart';
import '../grid_style.dart';

/// The label of a header cell, on one line or up to [maxLines], with the sort
/// arrow of a sorted column ([ascending] is `null` for an unsorted one).
/// Numeric columns are right-aligned with the arrow before the label, so the
/// arrow never touches the neighbouring column. When the table sorts by several
/// columns, [rank] is the number of the column's sort key (`GridSort.rankOf`),
/// drawn beside the arrow ([GridSortArrow.rank]).
class GridHeaderLabel extends StatelessWidget {
  const GridHeaderLabel(
    this.label, {
    super.key,
    this.numeric = false,
    this.centered = false,
    this.ascending,
    this.rank,
    this.maxLines = 1,
  });

  final String label;
  final bool numeric;
  final bool centered;
  final bool? ascending;
  final int? rank;

  /// The number of lines the label may wrap to. A grid whose header grows with
  /// its labels ([GridStyle.headerHeightOf]) passes two.
  final int maxLines;

  @override
  Widget build(BuildContext context) {
    final sorted = ascending != null;
    final arrow = sorted
        ? GridSortArrow(ascending: ascending!, rank: rank, rankBefore: numeric)
        : null;
    const gap = SizedBox(width: DsGrid.sortArrowGap);
    return Padding(
      padding: DsGrid.cellPadding,
      child: Row(
        mainAxisAlignment: centered
            ? MainAxisAlignment.center
            : (numeric ? MainAxisAlignment.end : MainAxisAlignment.start),
        children: [
          if (numeric && arrow != null) ...[arrow, gap],
          Flexible(
            child: Text(
              label,
              maxLines: maxLines,
              overflow: TextOverflow.ellipsis,
              textAlign: numeric ? TextAlign.right : TextAlign.left,
              style: GridStyle.of(context).headerText(sorted: sorted),
            ),
          ),
          if (!numeric && arrow != null) ...[gap, arrow],
        ],
      ),
    );
  }
}
