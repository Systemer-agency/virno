import 'package:material_ui/material_ui.dart';

import '../../semantics_id.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../status_glyph/status_glyph.dart';
import '../status_style.dart';

/// A status as an icon and a label in the colour of its [tone] on a plain
/// surface: journals, grids, the header of a document
/// («Стани, банери, статуси»).
///
/// [iconOnly] shows the icon alone, with the label as its tooltip and its
/// semantics label — the «Стан» column of a journal. [tooltip] replaces the
/// tooltip (more than the label says). [emphasis] makes the label strong.
class StatusBadge extends StatelessWidget {
  const StatusBadge({
    super.key,
    required this.tone,
    required this.icon,
    required this.label,
    this.iconOnly = false,
    this.tooltip,
    this.emphasis = false,
    this.maxLines = 1,
  });

  StatusBadge.of(
    StatusLook look, {
    Key? key,
    bool iconOnly = false,
    String? tooltip,
    bool emphasis = false,
  }) : this(
         key: key,
         tone: look.tone,
         icon: look.icon,
         label: look.label,
         iconOnly: iconOnly,
         tooltip: tooltip,
         emphasis: emphasis,
       );

  final StatusTone tone;
  final IconData icon;
  final String label;
  final bool iconOnly;
  final String? tooltip;
  final bool emphasis;

  /// The number of lines the label may take before it is cut. A narrow tile (a
  /// month of «Закриття періоду») gives it two, so «Потребує перезакриття» is
  /// not cut to «Потребує пере…».
  final int maxLines;

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme.toneColor(tone);
    final glyph = StatusGlyph(
      icon,
      size: DsStatus.icon,
      color: color,
      semanticLabel: iconOnly ? label : null,
    );
    final style = DsText.caption(context).copyWith(color: color);
    final Widget badge = iconOnly
        ? glyph
        : Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              glyph,
              const SizedBox(width: DsSpace.xs),
              Flexible(
                child: Text(
                  label,
                  maxLines: maxLines,
                  overflow: TextOverflow.ellipsis,
                  style: emphasis ? style.strong : style,
                ),
              ),
            ],
          );
    final hint = tooltip ?? (iconOnly ? label : null);
    return withSemanticsId(
      keyedId('status', key),
      hint == null || hint.isEmpty
          ? badge
          : Tooltip(message: hint, child: badge),
    );
  }
}
