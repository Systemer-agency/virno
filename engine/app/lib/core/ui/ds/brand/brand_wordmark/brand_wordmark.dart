import 'package:material_ui/material_ui.dart';

import '../brand_logo/brand_logo.dart';

/// The logo «virno» in the place of a heading or of a line of text: the name of
/// the theme «virno» in the list of themes, the heading of the login card. It is
/// [height] high, and its width follows the proportions of the word. A screen
/// reader reads [label].
class BrandWordmark extends StatelessWidget {
  const BrandWordmark({
    super.key,
    required this.label,
    this.height = lineHeight,
    this.writes = false,
  });

  /// The height in a line of body text: the letters are as tall as the small
  /// letters of a title, the check mark rises above them. The word is then
  /// a little wider than the least the brand book allows (72 px).
  static const double lineHeight = 24;

  /// What a screen reader hears.
  final String label;

  final double height;

  /// Whether the check mark is written when the logo appears
  /// ([BrandLogo.writes]).
  final bool writes;

  /// The width of the word at [height].
  static double widthOf(double height) => BrandLogo.widthOf(height);

  @override
  Widget build(BuildContext context) => Semantics(
    label: label,
    child: ExcludeSemantics(
      child: BrandLogo(height: height, writes: writes),
    ),
  );
}
