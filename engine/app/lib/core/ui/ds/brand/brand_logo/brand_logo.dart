import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_colors.dart';

import '../brand_outlines.dart';

/// The virno logo: the word «virno» with a small check mark in place of the
/// letter «v», [height] high; its width follows the proportions of the logo,
/// which is never stretched. It marks the program in every theme (it is a mark,
/// not a theme): the side menu, the login screen, «Про програму».
///
/// The theme sets the colours. In «virno» the check mark has a colour of its
/// own, the ink: crocus beside white letters on the fir menu
/// (`DsColors.navBrand`, `navBrandTick`), violet beside fir letters on a sheet
/// (`surfaceBrand`, `surfaceBrandTick`). The other themes paint the whole logo
/// in one colour, the brand colour of their menu; on a surface
/// ([colorOnSurface]) it stays where it is legible, else the logo takes the
/// text colour of the theme. A screen reader reads it as «virno».
///
/// [BrandLogo.mark] is the check mark alone, for the narrow menu, where the
/// whole word would be too small to read.
class BrandLogo extends StatelessWidget {
  const BrandLogo({
    super.key,
    this.height = minHeight,
    this.color,
    this.tickColor,
  }) : markOnly = false;

  const BrandLogo.mark({
    super.key,
    this.height = compactHeight,
    this.color,
    this.tickColor,
  }) : markOnly = true;

  /// The height of the logo on screen: the letters fill it, and the word is
  /// 79 px wide (the brand book allows no less than 72).
  static const double minHeight = 20;

  /// The height of the check mark in the narrow icon panel.
  static const double compactHeight = 22;

  /// The name a screen reader says.
  static const name = 'virno';

  final double height;

  /// The colour of the letters. If `null`, [colorOnSurface] is used.
  final Color? color;

  /// The colour of the check mark. If `null`, that of the letters ([color]),
  /// or [tickOnSurface] if they have none either.
  final Color? tickColor;

  /// Whether only the check mark is drawn ([BrandLogo.mark]).
  final bool markOnly;

  /// The colour of the letters on a surface of the [context] theme (the login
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

  /// The colour of the check mark on a surface: that of the theme
  /// (`DsColors.surfaceBrandTick`), else the colour of the letters.
  static Color tickOnSurface(BuildContext context) =>
      DsColors.of(context).surfaceBrandTick ?? colorOnSurface(context);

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
            tickColor: tickColor ?? color ?? tickOnSurface(context),
            markOnly: markOnly,
          ),
        ),
      ),
    ),
  );
}

/// Paints [BrandLogo] over its whole box: the letters in [color], the check
/// mark in [tickColor].
class BrandLogoPainter extends CustomPainter {
  BrandLogoPainter(this.color, {Color? tickColor, this.markOnly = false})
    : tickColor = tickColor ?? color;

  /// The colour the letters are painted in.
  final Color color;

  /// The colour the check mark is painted in.
  final Color tickColor;

  /// Whether the check mark alone fills the box.
  final bool markOnly;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.save();
    if (markOnly) {
      const box = BrandOutlines.tickBox;
      canvas
        ..scale(size.height / box.height)
        ..translate(-box.left, -box.top);
    } else {
      canvas
        ..scale(size.height / BrandOutlines.logoSize.height)
        ..drawPath(BrandLogo._letters, Paint()..color = color);
    }
    canvas
      ..drawPath(BrandLogo._tick, Paint()..color = tickColor)
      ..restore();
  }

  @override
  bool shouldRepaint(BrandLogoPainter old) =>
      old.color != color ||
      old.tickColor != tickColor ||
      old.markOnly != markOnly;
}
