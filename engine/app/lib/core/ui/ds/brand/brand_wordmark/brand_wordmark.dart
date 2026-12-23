import 'package:material_ui/material_ui.dart';

import '../brand_outlines.dart';

/// The word «chek chek» as the logo draws it, on one line (`logo-h.svg` of the
/// identity): the name of the theme «chek chek» in the list of themes. It is
/// [height] high, and its width follows the proportions of the word. It is
/// painted in [color], else in the colour of the surrounding text
/// (`DefaultTextStyle`), so a selected list entry paints it like its own text.
/// A screen reader reads [label].
class BrandWordmark extends StatelessWidget {
  const BrandWordmark({
    super.key,
    required this.label,
    this.height = lineHeight,
    this.color,
  });

  /// The height in a line of body text: the letters are as tall as the capitals
  /// and descenders of the text beside them.
  static const double lineHeight = 16;

  /// What a screen reader hears.
  final String label;

  final double height;

  /// If `null`, the colour of the surrounding text is used.
  final Color? color;

  /// The width of the word at [height].
  static double widthOf(double height) =>
      height *
      BrandOutlines.logoLineSize.width /
      BrandOutlines.logoLineSize.height;

  static final _outline = BrandOutlines.pathOf(BrandOutlines.logoLine);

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
          child: CustomPaint(painter: BrandWordmarkPainter(paint)),
        ),
      ),
    );
  }
}

/// Paints the letters of [BrandWordmark] in [color] over its whole box.
class BrandWordmarkPainter extends CustomPainter {
  BrandWordmarkPainter(this.color);

  /// The colour the word is painted in.
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final scale = size.height / BrandOutlines.logoLineSize.height;
    canvas
      ..save()
      ..scale(scale)
      ..drawPath(BrandWordmark._outline, Paint()..color = color)
      ..restore();
  }

  @override
  bool shouldRepaint(BrandWordmarkPainter old) => old.color != color;
}
