import 'package:material_ui/material_ui.dart';

import '../../brand/brand_logo/brand_logo.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';

/// The one card of a page that stands out: painted as the side menu of the theme
/// (its surface and its light, the colours of its text), with the check mark of
/// the program pale in the corner. A page has at most one: the money on the
/// dashboard. The [child] takes the colours of the menu, given by [foregroundOf]
/// and [figureOf].
class AccentCard extends StatelessWidget {
  const AccentCard({super.key, required this.child, this.padding});

  final Widget child;

  /// [DsSpace.xl] on every side when `null`.
  final EdgeInsetsGeometry? padding;

  /// The colour of the words on the card, and of the one large [figureOf] it.
  static Color foregroundOf(BuildContext context) =>
      DsColors.of(context).navForeground;

  static Color figureOf(BuildContext context) => DsColors.of(context).navBrand;

  /// The check mark of the program behind the text: its height, how far it
  /// stands out over the corner and how pale it is.
  static const double _mark = 132;
  static const double _markOut = 26;
  static const double _markOpacity = 0.09;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final shape = DsShape.of(context);
    final mark = figureOf(context).withValues(alpha: _markOpacity);
    final content = DefaultTextStyle.merge(
      style: TextStyle(color: foregroundOf(context)),
      child: Padding(
        padding: padding ?? const EdgeInsets.all(DsSpace.xl),
        child: child,
      ),
    );
    return Card(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      color: Colors.transparent,
      elevation: shape.elevationSurface,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(shape.radiusCard),
      ),
      child: DecoratedBox(
        decoration: colors.navSurface,
        child: DecoratedBox(
          decoration: colors.navLight ?? const BoxDecoration(),
          child: Stack(
            children: [
              Positioned(
                right: -_markOut,
                bottom: -_markOut,
                child: ExcludeSemantics(
                  child: BrandLogo.mark(
                    height: _mark,
                    color: mark,
                    tickColor: mark,
                  ),
                ),
              ),
              content,
            ],
          ),
        ),
      ),
    );
  }
}
