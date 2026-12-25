import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_colors.dart';

import '../brand_outlines.dart';

/// The virno logo: the word «virno» with a long check mark in place of the
/// letter «v», in one colour, [height] high; its width follows the proportions
/// of the logo, which is never stretched. It marks the program in every theme
/// (it is a mark, not a theme): the side menu, the login screen, «Про
/// програму».
///
/// The theme sets the colour: the brand colour of the menu
/// (`DsColors.navBrand`), white on the fir menu of «virno». On a surface
/// ([colorOnSurface]) «virno» paints it fir (`surfaceBrand`); in the other
/// themes the colour of the menu stays where it is legible, else the logo takes
/// the text colour of the theme. A screen reader reads it as «virno».
///
/// [BrandLogo.mark] is the check mark alone, for the narrow menu, where the
/// whole word would be too small to read.
class BrandLogo extends StatelessWidget {
  const BrandLogo({super.key, this.height = minHeight, this.color})
    : markOnly = false;

  const BrandLogo.mark({super.key, this.height = compactHeight, this.color})
    : markOnly = true;

  /// The height of the logo on screen: the check mark fills it and rises above
  /// the letters, and the word is 78 px wide (the brand book allows no less
  /// than 72).
  static const double minHeight = 24;

  /// The height of the check mark in the narrow icon panel.
  static const double compactHeight = 22;

  /// The name a screen reader says.
  static const name = 'virno';

  final double height;

  /// The colour of the logo. If `null`, [colorOnSurface] is used.
  final Color? color;

  /// Whether only the check mark is drawn ([BrandLogo.mark]).
  final bool markOnly;

  /// The colour of the logo on a surface of the [context] theme (the login
  /// card, a dialog): that of the theme (`DsColors.surfaceBrand`), else the
  /// menu's brand colour where it is legible on the surface (3 : 1, as for a
  /// graphic), else the surface text colour. Otherwise the white mark of the
  /// navy menu in «Скарбниця» would vanish on a white card.
  static Color colorOnSurface(BuildContext context) {
    final colors = DsColors.of(context);
    if (colors.surfaceBrand case final own?) return own;
    final brand = colors.navBrand;
    final scheme = Theme.of(context).colorScheme;
    final a = brand.computeLuminance();
    final b = scheme.surface.computeLuminance();
    final ratio = (math.max(a, b) + 0.05) / (math.min(a, b) + 0.05);
    return ratio >= 3 ? brand : scheme.onSurface;
  }

  /// The width of a logo [height] high.
  static double widthOf(double height) =>
      height * BrandOutlines.logoSize.width / BrandOutlines.logoSize.height;

  /// The width of the check mark alone [height] high.
  static double markWidthOf(double height) =>
      height * BrandOutlines.tickBox.width / BrandOutlines.tickBox.height;

  static final _letters = BrandOutlines.pathOf(BrandOutlines.letters);
  static final _tick = BrandOutlines.pathOf(BrandOutlines.tick);

  @override
  Widget build(BuildContext context) => Semantics(
    label: name,
    image: true,
    child: ExcludeSemantics(
      child: SizedBox(
        width: markOnly ? markWidthOf(height) : widthOf(height),
        height: height,
        child: CustomPaint(
          painter: BrandLogoPainter(
            color ?? colorOnSurface(context),
            markOnly: markOnly,
          ),
        ),
      ),
    ),
  );
}

/// Paints [BrandLogo] in [color] over its whole box.
class BrandLogoPainter extends CustomPainter {
  const BrandLogoPainter(this.color, {this.markOnly = false});

  /// The colour the logo is painted in.
  final Color color;

  /// Whether the check mark alone fills the box.
  final bool markOnly;

  @override
  void paint(Canvas canvas, Size size) {
    final ink = Paint()..color = color;
    canvas.save();
    if (markOnly) {
      const box = BrandOutlines.tickBox;
      canvas
        ..scale(size.height / box.height)
        ..translate(-box.left, -box.top);
    } else {
      canvas
        ..scale(size.height / BrandOutlines.logoSize.height)
        ..drawPath(BrandLogo._letters, ink);
    }
    canvas
      ..drawPath(BrandLogo._tick, ink)
      ..restore();
  }

  @override
  bool shouldRepaint(BrandLogoPainter old) =>
      old.color != color || old.markOnly != markOnly;
}
