import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_hover.dart';
import '../../tokens/ds_tokens.dart';

/// A part of a tile that opens something: a line of a list, a cell between the
/// lines of a grid, or a small tile whole. Under the mouse it gets the light fill of the program
/// ([DsHover]); with the keyboard on it, a thick line of ink inside its edge. It
/// lies on a [Material] of the sheet and has no edge of its own.
class InkCell extends StatefulWidget {
  const InkCell({
    super.key,
    required this.child,
    this.onTap,
    this.focusNode,
    this.canRequestFocus,
    this.autofocus = false,
    this.radius = 0,
    this.color,
  });

  final Widget child;
  final VoidCallback? onTap;
  final FocusNode? focusNode;

  /// Whether the cell takes the focus; by default, when it opens something.
  final bool? canRequestFocus;
  final bool autofocus;

  /// The radius of the corners of the fill and of the line of the focus.
  final double radius;

  /// The colour of the text of the cell, which the fill and the line are made of;
  /// `null` for the ink of the theme.
  final Color? color;

  @override
  State<InkCell> createState() => _InkCellState();
}

class _InkCellState extends State<InkCell> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final ink = widget.color ?? Theme.of(context).colorScheme.onSurface;
    final radius = BorderRadius.circular(widget.radius);
    return InkWell(
      focusNode: widget.focusNode,
      autofocus: widget.autofocus,
      canRequestFocus: widget.canRequestFocus ?? widget.onTap != null,
      onTap: widget.onTap,
      borderRadius: radius,
      overlayColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.pressed)
            ? ink.withValues(alpha: DsHover.pressedOpacity)
            : states.contains(WidgetState.hovered)
            ? ink.withValues(alpha: DsHover.opacity)
            : Colors.transparent,
      ),
      hoverDuration: DsHover.fade,
      onFocusChange: (on) => setState(() => _focused = on),
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: radius,
          border: _focused ? Border.all(color: ink, width: DsLine.block) : null,
        ),
        child: widget.child,
      ),
    );
  }
}
