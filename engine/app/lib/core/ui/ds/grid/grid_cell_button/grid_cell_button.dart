import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// The button at the right edge of the current cell in an editable grid
/// (`TableSectionGrid`): the calendar for a date cell, the picker for a code.
/// It is for the mouse only: F4 opens the same from the keyboard, so the button
/// is not a focus stop.
class DsGridCellButton extends StatelessWidget {
  const DsGridCellButton({
    super.key,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
  });

  /// The width the button takes at the right edge of its cell. A column whose
  /// current cell shows the button is that much wider, so the editor beside it
  /// fits the whole value.
  static const double width = DsSize.iconSm + DsSpace.xs;

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => ExcludeFocus(
    child: IconButton(
      tooltip: tooltip,
      onPressed: onPressed,
      icon: Icon(icon),
      iconSize: DsSize.iconSm,
      padding: EdgeInsets.zero,
      visualDensity: VisualDensity.compact,
      style: IconButton.styleFrom(
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      ),
      constraints: const BoxConstraints.tightFor(
        width: width,
        height: DsSize.iconSm + DsSpace.xs,
      ),
    ),
  );
}
