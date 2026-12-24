import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';

/// A pictogram on a small rounded block of the accent: before the title of a
/// card, the name of the organization, a figure of the dashboard. With a [tone]
/// the block is the pale fill of that status. Decoration: a screen reader reads
/// the text beside it.
class IconMark extends StatelessWidget {
  const IconMark(
    this.icon, {
    super.key,
    this.tone,
    this.size = DsSize.iconMark,
  });

  final IconData icon;

  /// `null` is the accent of the theme.
  final StatusTone? tone;

  /// The side of the block; the pictogram takes [iconShare] of it.
  final double size;

  static const double iconShare = 0.62;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    final tone = this.tone;
    return ExcludeSemantics(
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: tone == null
              ? scheme.secondaryContainer
              : scheme.toneContainer(tone),
          borderRadius: BorderRadius.circular(
            size > DsSize.control ? shape.radiusCard : shape.radiusTooltip,
          ),
        ),
        child: SizedBox.square(
          dimension: size,
          child: Icon(
            icon,
            size: size * iconShare,
            color: tone == null
                ? scheme.onSecondaryContainer
                : scheme.onToneContainer(tone),
          ),
        ),
      ),
    );
  }
}
