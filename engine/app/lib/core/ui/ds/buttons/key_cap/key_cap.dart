import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../page/page_style.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';

/// The key of a button drawn as a small key cap: «1» of a «Створити» cell,
/// «Ctrl+K» of the search in the top bar. It only shows the key; the button
/// around it names the key to a screen reader.
class KeyCap extends StatelessWidget {
  const KeyCap(this.text, {super.key, this.color});

  final String text;

  /// The colour of the letters and, paler, of the edge; `null` is the muted
  /// text of the surface.
  final Color? color;

  /// The text of a key cap: what a button that measures itself needs.
  static TextStyle styleOf(BuildContext context) =>
      DsText.caption(context).copyWith(fontFeatures: DsFont.tabularFigures);

  /// The width of the cap of [text].
  static double widthOf(BuildContext context, String text) {
    final painter = TextPainter(
      text: TextSpan(text: text, style: styleOf(context)),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
      maxLines: 1,
    )..layout();
    final width = painter.width + 2 * DsSpace.xs;
    painter.dispose();
    return width < DsWorkspace.keyCap ? DsWorkspace.keyCap : width;
  }

  @override
  Widget build(BuildContext context) {
    final shape = DsShape.of(context);
    final ink = color ?? Theme.of(context).colorScheme.onSurfaceVariant;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: shape.outlined
            ? ink.withValues(alpha: DsWorkspace.keyCapFill)
            : null,
        border: shape.outlined
            ? Border.all(color: ink.withValues(alpha: DsWorkspace.keyCapEdge))
            : null,
        borderRadius: BorderRadius.circular(
          math.min(shape.radiusMark, DsSpace.sm),
        ),
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minWidth: DsWorkspace.keyCap),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xs),
          child: Text(
            text,
            maxLines: 1,
            textAlign: TextAlign.center,
            style: styleOf(context).copyWith(color: ink),
          ),
        ),
      ),
    );
  }
}
