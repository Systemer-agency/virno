import 'package:material_ui/material_ui.dart';

import '../brand_logo/brand_logo.dart';
import '../brand_outlines.dart';

/// The logo «virno» in a line of text: the name of the theme «virno» in the
/// list of themes, the heading of the login card. It is [height] high, and its
/// width follows the proportions of the word. The letters are painted in
/// [color], else in the colour of the surrounding text (`DefaultTextStyle`), so
/// a selected list entry paints it like its own text; the check mark in
/// [tickColor], else in the colour of the letters. A screen reader reads
/// [label].
class BrandWordmark extends StatelessWidget {
  const BrandWordmark({
    super.key,
    required this.label,
    this.height = lineHeight,
    this.color,
    this.tickColor,
  });

  /// The height in a line of body text: the letters are as tall as the capitals
  /// of the text beside them, the check mark rises above them.
  static const double lineHeight = 20;

  /// What a screen reader hears.
  final String label;

  final double height;

  /// If `null`, the colour of the surrounding text is used.
  final Color? color;

  /// If `null`, the colour of the letters is used.
  final Color? tickColor;

  /// The width of the word at [height].
  static double widthOf(double height) =>
      height * BrandOutlines.logoSize.width / BrandOutlines.logoSize.height;

  @override
  Widget build(BuildContext context) {
    final paint =
        color ??
        DefaultTextStyle.of(context).style.color ??
        Theme.of(context).colorScheme.onSurface;
    return Semantics(
      label: label,
      child: ExcludeSemantics(
        child: SizedBox(
          width: widthOf(height),
          height: height,
          child: CustomPaint(
            painter: BrandLogoPainter(paint, tickColor: tickColor),
          ),
        ),
      ),
    );
  }
}
