import 'package:material_ui/material_ui.dart';

import '../../icons/ds_icons.dart';
import '../../tokens/ds_tokens.dart';
import '../grid_style.dart';

/// The ↑ / ↓ next to the label of the sorted column.
///
/// With [rank] (a table sorted by several columns, `GridSort.rankOf`), a small
/// key number (1, 2, 3) sits beside the arrow, raised like a superscript, on
/// the side away from the label ([rankBefore] puts it left of the arrow, for a
/// label that follows the arrow). It is drawn in the cell padding and takes no
/// extra room, so a label never moves or gets cut when a second key is added
/// («Таблиці»).
class GridSortArrow extends StatelessWidget {
  const GridSortArrow({
    super.key,
    required this.ascending,
    this.rank,
    this.rankBefore = false,
  });

  final bool ascending;

  /// The sort key number, or `null` if the table sorts by one column.
  final int? rank;

  /// Whether the number goes left of the arrow (when the label is to its
  /// right).
  final bool rankBefore;

  /// The widget key of the sort key number, for harnesses.
  static const rankKey = Key('grid-sort-rank');

  @override
  Widget build(BuildContext context) {
    final icon = Icon(
      ascending ? DsIcons.arrowUp : DsIcons.arrowDown,
      size: DsGrid.sortArrowSize,
    );
    final rank = this.rank;
    if (rank == null) return icon;
    const offset = DsGrid.sortArrowSize - DsGrid.sortRankOverlap;
    return SizedBox.square(
      dimension: DsGrid.sortArrowSize,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          icon,
          Positioned(
            top: -DsGrid.sortRankRaise,
            left: rankBefore ? null : offset,
            right: rankBefore ? offset : null,
            // The header gives its name to semantics; the arrows show the order
            // visually.
            child: ExcludeSemantics(
              child: Text(
                '$rank',
                key: rankKey,
                textScaler: TextScaler.noScaling,
                style: TextStyle(
                  fontSize: DsFontSize.small,
                  fontWeight: DsFontWeight.strong,
                  height: 1,
                  color: IconTheme.of(context).color,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
