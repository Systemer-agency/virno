import 'package:material_ui/material_ui.dart';

import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../status_glyph/status_glyph.dart';
import '../status_style.dart';

/// A status, a count or a mark in a small label filled with its [tone]: ЄРПН state
/// in a grid, the state of a submission, «Прострочено: 2», the readiness of
/// a help page. Fits a grid row. [icon] is optional.
class StatusPill extends StatelessWidget {
  const StatusPill({
    super.key,
    required this.tone,
    required this.label,
    this.icon,
    this.tooltip,
  });

  StatusPill.of(StatusLook look, {Key? key, String? tooltip})
    : this(
        key: key,
        tone: look.tone,
        label: look.label,
        icon: look.icon,
        tooltip: tooltip,
      );

  final StatusTone tone;
  final String label;
  final IconData? icon;
  final String? tooltip;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final fg = scheme.onToneContainer(tone);
    final pill = DecoratedBox(
      decoration: ShapeDecoration(
        color: scheme.toneContainer(tone),
        shape: DsShape.of(context).markShape,
      ),
      child: Padding(
        padding: DsStatus.pillPadding,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (icon case final i?) ...[
              StatusGlyph(i, size: DsStatus.pillIcon, color: fg),
              const SizedBox(width: DsSpace.xs),
            ],
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: DsText.caption(context)
                    .copyWith(color: fg)
                    .strong
                    .tabular,
              ),
            ),
          ],
        ),
      ),
    );
    final t = tooltip;
    return withSemanticsId(
      keyedId('status', key),
      t == null || t.isEmpty ? pill : Tooltip(message: t, child: pill),
    );
  }
}
