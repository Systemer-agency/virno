import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';
import '../grid_style.dart';

/// The totals line pinned under the rows of a grid («Разом: …»): the header
/// colour, a line above (painted thick or double if the theme says so,
/// `DsShape.gridFooterRule`) and the totals text style.
///
/// [GridFooter.new] lays [children] out right-aligned with a gap between them;
/// [GridFooter.cells] takes a ready row of cells aligned with the columns (the
/// totals of a report).
class GridFooter extends StatelessWidget {
  const GridFooter({super.key, required List<Widget> this.children})
    : child = null;

  const GridFooter.cells({super.key, required Widget this.child})
    : children = null;

  final List<Widget>? children;
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    final style = GridStyle.of(context);
    final items = children;
    return Container(
      height: DsGrid.footerHeight,
      decoration: style.footerDecoration,
      // The thick or doubled rule of the theme over the thin line above.
      foregroundDecoration: style.footerForeground(),
      padding: items == null ? null : DsGrid.cellPadding,
      alignment: Alignment.centerRight,
      child: DefaultTextStyle.merge(
        style: style.totalText,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        child:
            child ??
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                for (var i = 0; i < items!.length; i++) ...[
                  if (i > 0) const SizedBox(width: DsSpace.xl),
                  Flexible(child: items[i]),
                ],
              ],
            ),
      ),
    );
  }
}
