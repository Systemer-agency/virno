import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_colors.dart';
import '../../tokens/ds_tokens.dart';
import '../brand_outlines.dart';

/// The logo of virno: the lowercase word whose first letter is the check mark,
/// [height] high; its width follows the proportions of the logo, which is never
/// stretched, tilted or framed. The check mark is green and the letters are ink;
/// on the side panel ([onPanel]) they take the colours of the panel, and on the
/// tab of its open section ([onTab]) those of the tab. A screen reader reads it
/// as «virno».
///
/// With [writes] the word stands there from the first frame and the check mark
/// is written after it, once ([DsDuration.check]): the login, the first start.
///
/// [BrandLogo.mark] is the check mark alone, for the narrow panel, where the
/// whole word would be less than the 72 px the brand book allows.
class BrandLogo extends StatelessWidget {
  const BrandLogo({
    super.key,
    this.height = panelHeight,
    this.onPanel = false,
    this.onTab = false,
    this.writes = false,
  }) : markOnly = false;

  const BrandLogo.mark({
    super.key,
    this.height = markHeight,
    this.onPanel = false,
    this.onTab = false,
    this.writes = false,
  }) : markOnly = true;

  /// The height of the logo in the side panel: the word is 114 px wide.
  static const double panelHeight = 44;

  /// The height of the check mark in the narrow panel.
  static const double markHeight = 34;

  /// The name a screen reader says.
  static const name = 'virno';

  final double height;

  /// Whether the logo stands on the side panel or another surface of its colour.
  final bool onPanel;

  /// Whether the logo stands on the tab of the open section of that panel.
  final bool onTab;

  /// Whether the check mark is written when the logo appears.
  final bool writes;

  /// Whether only the check mark is drawn ([BrandLogo.mark]).
  final bool markOnly;

  /// The width of a logo [height] high.
  static double widthOf(double height) =>
      height * BrandOutlines.logoSize.width / BrandOutlines.logoSize.height;

  /// The width of the check mark alone [height] high.
  static double markWidthOf(double height) =>
      height * BrandOutlines.tickBox.width / BrandOutlines.tickBox.height;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    Widget logo(double written) => CustomPaint(
      painter: BrandLogoPainter(
        letters: onTab
            ? colors.navSelectedForeground
            : onPanel
            ? colors.navBrand
            : Theme.of(context).colorScheme.onSurface,
        check: onTab
            ? colors.navSelectedCheck
            : onPanel
            ? colors.navCheck
            : colors.check,
        markOnly: markOnly,
        written: written,
      ),
    );
    return Semantics(
      label: name,
      image: true,
      child: ExcludeSemantics(
        child: SizedBox(
          width: markOnly ? markWidthOf(height) : widthOf(height),
          height: height,
          child: writes
              ? TweenAnimationBuilder<double>(
                  tween: Tween(
                    begin: DsMotion.reduced(context) ? 1 : 0,
                    end: 1,
                  ),
                  duration: DsMotion.of(context, DsDuration.check),
                  curve: DsMotion.check,
                  builder: (context, written, _) => logo(written),
                )
              : logo(1),
        ),
      ),
    );
  }
}

/// Paints [BrandLogo] over its whole box: the [letters], and the [check] mark as
/// far as it is [written].
class BrandLogoPainter extends CustomPainter {
  const BrandLogoPainter({
    required this.letters,
    required this.check,
    this.markOnly = false,
    this.written = 1,
  });

  final Color letters;
  final Color check;

  /// Whether the check mark alone fills the box.
  final bool markOnly;

  /// How much of the check mark is there, 0…1, from the left.
  final double written;

  static final _letters = BrandOutlines.pathOf(BrandOutlines.letters);
  static final _tick = BrandOutlines.pathOf(BrandOutlines.tick);

  @override
  void paint(Canvas canvas, Size size) {
    const box = BrandOutlines.tickBox;
    canvas.save();
    if (markOnly) {
      canvas
        ..scale(size.height / box.height)
        ..translate(-box.left, -box.top);
    } else {
      canvas
        ..scale(size.height / BrandOutlines.logoSize.height)
        ..drawPath(_letters, Paint()..color = letters);
    }
    if (written < 1) {
      canvas.clipRect(
        Rect.fromLTWH(box.left, box.top, box.width * written, box.height),
      );
    }
    canvas
      ..drawPath(_tick, Paint()..color = check)
      ..restore();
  }

  @override
  bool shouldRepaint(BrandLogoPainter old) =>
      old.letters != letters ||
      old.check != check ||
      old.markOnly != markOnly ||
      old.written != written;
}
