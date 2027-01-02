import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_ground.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';

/// A card that opens something: a sheet with an even line around it, and under
/// the mouse the line turns to ink, so that a card to press is told from a card
/// to read. The whole card is the target; for the keyboard the line is a thick
/// one of ink.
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

  /// The chosen one of several cards: a line of ink, two pixels wide.
  final bool isSelected;

  @override
  State<LiftCard> createState() => LiftCardState();
}

class LiftCardState extends State<LiftCard> {
  bool _hovered = false;
  bool _focused = false;

  /// Whether the card answers to the mouse now.
  bool get isRaised => _hovered && widget.onTap != null;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    return DsCard(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      color: widget.color,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(shape.radiusCard),
        side: _focused
            ? BorderSide(color: scheme.onSurface, width: DsLine.focus)
            : widget.isSelected
            ? BorderSide(color: scheme.onSurface, width: DsLine.block)
            : isRaised
            ? BorderSide(color: scheme.onSurface)
            : shape.tileSide(scheme),
      ),
      child: InkWell(
        focusNode: widget.focusNode,
        canRequestFocus: widget.canRequestFocus ?? widget.onTap != null,
        // The line is the answer to the mouse and the keyboard: no fill over
        // the text.
        hoverColor: Colors.transparent,
        focusColor: Colors.transparent,
        onFocusChange: (on) => setState(() => _focused = on),
        onHover: (on) => setState(() => _hovered = on),
        onTap: widget.onTap,
        child: widget.child,
      ),
    );
  }
}
