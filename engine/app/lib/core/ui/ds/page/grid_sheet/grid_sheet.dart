import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_ground.dart';
import '../../tokens/ds_tokens.dart';
import '../page_style.dart';

/// The tile of a table that fills the body of a page: white, with eased corners,
/// in the [margin] of the page, the same on every list. In a phone window the width
/// is dear, so the rows go from edge to edge.
class GridSheet extends StatelessWidget {
  const GridSheet({super.key, required this.child, this.margin = DsPage.body});

  /// The table (or what stands in its place: a skeleton, an error, «no rows»).
  final Widget child;

  /// The room around the card; [EdgeInsets.zero] in a body with a padding of
  /// its own.
  final EdgeInsets margin;

  /// The margin of a sheet under a row of filters or buttons, which keeps its
  /// own gap to it.
  static const EdgeInsets underToolbar = EdgeInsets.fromLTRB(
    DsPage.gutter,
    0,
    DsPage.gutter,
    DsPage.gutter,
  );

  @override
  Widget build(BuildContext context) =>
      DsBreakpoint.isCompactWindow(MediaQuery.sizeOf(context))
      ? child
      : Padding(
          padding: margin,
          child: DsCard(clipBehavior: Clip.antiAlias, child: child),
        );
}
