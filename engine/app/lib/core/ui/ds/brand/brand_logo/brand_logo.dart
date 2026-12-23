import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_colors.dart';

import '../brand_outlines.dart';

/// The chekchek logo: the vertical «chek / chek» of the identity, in one
/// colour, [height] high; its width follows the proportions of the logo, which
/// is never stretched. It marks the program in every theme (it is a mark, not a
/// theme): the side menu, the login screen, «Про програму».
///
/// The theme sets the colour, as the landing page logo takes `currentColor`:
/// the brand colour of the menu (`DsColors.navBrand`), which is burgundy in
/// «chek chek», white on the navy menu of «Скарбниця» and yellow in «Вечірня».
/// On a
/// surface ([colorOnSurface]) the logo keeps that colour where it is legible,
/// else takes the text colour of the theme. A screen reader reads it as
/// «chekchek».
class BrandLogo extends StatelessWidget {
  const BrandLogo({super.key, this.height = minHeight, this.color});

  /// The height of the logo on screen (32 px in the brand identity).
  static const double minHeight = 32;

  /// The height in the narrow icon panel (the same «chek / chek», only
  /// smaller).
  static const double compactHeight = 24;

  /// The name a screen reader says.
  static const name = 'chekchek';

  final double height;

  /// If `null`, [colorOnSurface] is used.
  final Color? color;

  /// The logo colour on a surface of the [context] theme (the login card, a
  /// dialog): the menu's brand colour where it is legible on the surface (3 :
  /// 1, as for a graphic), else the surface text colour. Otherwise the white
  /// mark of the navy menu in «Скарбниця» would vanish on a white card.
  static Color colorOnSurface(BuildContext context) {
    final brand = DsColors.of(context).navBrand;
    final scheme = Theme.of(context).colorScheme;
    final a = brand.computeLuminance();
    final b = scheme.surface.computeLuminance();
    final ratio = (math.max(a, b) + 0.05) / (math.min(a, b) + 0.05);
    return ratio >= 3 ? brand : scheme.onSurface;
  }

  /// The width of a logo [height] high.
  static double widthOf(double height) =>
      height * BrandOutlines.logoSize.width / BrandOutlines.logoSize.height;

  static final _outline = BrandOutlines.pathOf(BrandOutlines.logo);

  @override
  Widget build(BuildContext context) => Semantics(
    label: name,
    image: true,
    child: ExcludeSemantics(
      child: SizedBox(
        width: widthOf(height),
        height: height,
        child: CustomPaint(
          painter: BrandLogoPainter(color ?? colorOnSurface(context)),
        ),
      ),
    ),
  );
}

/// Paints the letters of [BrandLogo] in [color] over its whole box.
class BrandLogoPainter extends CustomPainter {
  BrandLogoPainter(this.color);

  /// The colour the logo is painted in.
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final scale = size.height / BrandOutlines.logoSize.height;
    canvas
      ..save()
      ..scale(scale)
      ..drawPath(BrandLogo._outline, Paint()..color = color)
      ..restore();
  }

  @override
  bool shouldRepaint(BrandLogoPainter old) => old.color != color;
}
