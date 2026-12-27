import 'package:material_ui/material_ui.dart';

import '../../icons/duo_icon/duo_icon.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';

/// A pictogram before a title: of a block, a step of the first start, in ink with
/// its light ([DuoIcon]). With a [tone] it stands on a small block of the pale fill
/// of that status, beside the word that names it. Decoration: a screen reader reads
/// the text beside it.
class IconMark extends StatelessWidget {
  const IconMark(
    this.icon, {
    super.key,
    this.tone,
    this.size = DsSize.iconMark,
  });

  final IconData icon;

  /// `null` is ink with no block under it.
  final StatusTone? tone;

  /// The side of the box: the pictogram fills it, or takes [iconShare] of it on
  /// a block of a [tone].
  final double size;

  static const double iconShare = 0.7;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tone = this.tone;
    if (tone == null) {
      return ExcludeSemantics(child: DuoIcon(icon, size: size));
    }
    return ExcludeSemantics(
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: scheme.toneContainer(tone),
          borderRadius: BorderRadius.circular(DsShape.of(context).radiusMark),
        ),
        child: SizedBox.square(
          dimension: size,
          child: Icon(
            icon,
            size: size * iconShare,
            color: scheme.onToneContainer(tone),
          ),
        ),
      ),
    );
  }
}
