import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_shape.dart';

/// A card that opens something: the same sheet as every card of the page, and
/// under the mouse it rises a little (a deeper shadow in a theme with shadows, a
/// darker hairline in every theme), so that a card to press is told from a card
/// to read. The whole card is the target; a finger and the keyboard see no
/// lift, the focus fill of the theme marks the card for the keyboard.
///
/// Without [onTap] it is a still card.
class LiftCard extends StatefulWidget {
  const LiftCard({
    super.key,
    required this.child,
    this.onTap,
    this.focusNode,
    this.canRequestFocus,
    this.color,
    this.isSelected = false,
  });

  final Widget child;
  final VoidCallback? onTap;
  final FocusNode? focusNode;

  /// Whether the card takes the focus; by default, when it opens something.
  final bool? canRequestFocus;

  /// The fill of the card; `null` for the sheet of the theme.
  final Color? color;

  /// The chosen one of several cards: an edge of the accent, two pixels wide.
  final bool isSelected;

  /// The depth of a card under the mouse in a theme with shadows.
  static const double raised = 6;

  @override
  State<LiftCard> createState() => LiftCardState();
}

class LiftCardState extends State<LiftCard> {
  bool _hovered = false;

  /// Whether the card is risen now.
  bool get isRaised => _hovered && widget.onTap != null;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    final up = isRaised;
    return Card(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      color: widget.color,
      elevation: up && shape.elevationSurface > 0
          ? LiftCard.raised
          : shape.elevationSurface,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(shape.radiusCard),
        side: widget.isSelected
            ? BorderSide(color: scheme.primary, width: 2)
            : BorderSide(
                color: up
                    ? Color.lerp(scheme.outlineVariant, scheme.outline, 0.6)!
                    : scheme.outlineVariant,
              ),
      ),
      child: InkWell(
        focusNode: widget.focusNode,
        canRequestFocus: widget.canRequestFocus ?? widget.onTap != null,
        // The lift is the answer to the mouse: no fill over the text.
        hoverColor: Colors.transparent,
        onHover: (on) => setState(() => _hovered = on),
        onTap: widget.onTap,
        child: widget.child,
      ),
    );
  }
}
