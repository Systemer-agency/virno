import 'package:material_ui/material_ui.dart';

import '../../icons/ds_icons.dart';
import '../check_mark/check_mark.dart';
import '../status_style.dart';

/// The picture of a state: its [icon] in [color], or, for «done» ([DsIcons.check]),
/// the green check mark ([CheckMark]). When a state on screen becomes «done» (the
/// document was posted, the month closed), the mark is written; a state that was
/// done when the screen opened is simply there.
class StatusGlyph extends StatefulWidget {
  const StatusGlyph(
    this.icon, {
    super.key,
    required this.color,
    this.size = DsStatus.icon,
    this.checkColor,
    this.semanticLabel,
  });

  final IconData icon;
  final Color color;
  final double size;

  /// The colour of the check mark where its green would not be seen; `null` is
  /// the green.
  final Color? checkColor;

  final String? semanticLabel;

  @override
  State<StatusGlyph> createState() => _StatusGlyphState();
}

class _StatusGlyphState extends State<StatusGlyph> {
  bool _became = false;

  @override
  void didUpdateWidget(StatusGlyph old) {
    super.didUpdateWidget(old);
    if (old.icon != widget.icon) _became = widget.icon == DsIcons.check;
  }

  @override
  Widget build(BuildContext context) => widget.icon == DsIcons.check
      ? CheckMark(
          size: widget.size,
          writes: _became,
          color: widget.checkColor,
          semanticLabel: widget.semanticLabel,
        )
      : Icon(
          widget.icon,
          size: widget.size,
          color: widget.color,
          semanticLabel: widget.semanticLabel,
        );
}
