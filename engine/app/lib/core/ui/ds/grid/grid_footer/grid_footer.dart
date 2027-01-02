import 'package:material_ui/material_ui.dart';

import '../../page/keep_clear.dart';
import '../../tokens/ds_density.dart';
import '../../tokens/ds_tokens.dart';
import '../grid_style.dart';

/// The totals line pinned under the rows of a grid («Разом: …»): the header
/// colour, a line of ink above and the totals text style. Nothing floats over it
/// ([KeepClear]): it does not scroll from under what would.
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
    return KeepClear(
      child: Container(
        height: DsGridSize.of(context).footer,
        decoration: style.footerDecoration,
        // The line of ink over the thin line above.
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
      ),
    );
  }
}
