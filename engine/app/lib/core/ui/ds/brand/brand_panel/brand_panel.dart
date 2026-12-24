import 'package:material_ui/material_ui.dart';

import '../../feedback/entrance/entrance.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../brand_logo/brand_logo.dart';

/// The program's own side of a window where nobody has signed in yet: the
/// surface and the light of the side menu, the logo writing itself (the check
/// mark is drawn as a pen draws it), what the program is and a few [points]
/// about it, coming in one after another. It moves once and then stands still;
/// with system animations off it is there at once.
class BrandPanel extends StatelessWidget {
  const BrandPanel({
    super.key,
    required this.title,
    required this.text,
    this.points = const [],
  });

  final String title;
  final String text;
  final List<(IconData, String)> points;

  static const double _logoHeight = 52;
  static const double _textWidth = 440;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    return BrandBackdrop(
      child: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(DsSpace.xxl * 2),
          child: SizedBox(
            width: _textWidth,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                BrandLogoWriting(
                  height: _logoHeight,
                  color: colors.navBrand,
                  tickColor: colors.navBrandTick ?? colors.navBrand,
                ),
                const SizedBox(height: DsSpace.xxl * 2),
                DsEntrance(
                  order: 2,
                  child: Text(
                    title,
                    style: DsText.display(context)
                        .copyWith(color: colors.navBrand),
                  ),
                ),
                const SizedBox(height: DsSpace.md),
                DsEntrance(
                  order: 3,
                  child: Text(
                    text,
                    style: TextStyle(color: colors.navForeground),
                  ),
                ),
                const SizedBox(height: DsSpace.xxl),
                for (final (i, (icon, point)) in points.indexed)
                  DsEntrance(
                    order: 4 + i,
                    child: Padding(
                      padding: const EdgeInsets.only(bottom: DsSpace.lg),
                      child: _Point(icon: icon, text: point),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The surface and the light of the side menu over the whole space, with the
/// check mark of the logo behind [child]: large, pale, cut by the lower corner.
/// Behind [BrandPanel] and the card of the first start.
class BrandBackdrop extends StatelessWidget {
  const BrandBackdrop({super.key, required this.child});

  final Widget child;

  static const double _markHeight = 460;
  static const double _markOut = 90;
  static const double _markOpacity = 0.05;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final pale = colors.navBrand.withValues(alpha: _markOpacity);
    return DecoratedBox(
      decoration: colors.navSurface,
      child: DecoratedBox(
        decoration: colors.navLight ?? const BoxDecoration(),
        child: ClipRect(
          child: Stack(
            fit: StackFit.expand,
            children: [
              Positioned(
                right: -_markOut,
                bottom: -_markOut,
                child: ExcludeSemantics(
                  child: BrandLogo.mark(
                    height: _markHeight,
                    color: pale,
                    tickColor: pale,
                  ),
                ),
              ),
              child,
            ],
          ),
        ),
      ),
    );
  }
}

class _Point extends StatelessWidget {
  const _Point({required this.icon, required this.text});

  final IconData icon;
  final String text;

  /// The block behind the pictogram: the light of the panel, a little stronger.
  static const double _blockOpacity = 0.12;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final tick = colors.navBrandTick ?? colors.navBrand;
    return Row(
      children: [
        ExcludeSemantics(
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: tick.withValues(alpha: _blockOpacity),
              borderRadius: BorderRadius.circular(
                DsShape.of(context).radiusControl,
              ),
            ),
            child: SizedBox.square(
              dimension: DsSize.control,
              child: Icon(icon, size: DsSize.iconMd, color: tick),
            ),
          ),
        ),
        const SizedBox(width: DsSpace.lg),
        Expanded(
          child: Text(text, style: TextStyle(color: colors.navForeground)),
        ),
      ],
    );
  }
}

/// The logo appearing from its left edge to its right one: first the check mark
/// is drawn, then the letters follow ([DsDuration.draw]).
class BrandLogoWriting extends StatelessWidget {
  const BrandLogoWriting({
    super.key,
    required this.height,
    required this.color,
    required this.tickColor,
  });

  final double height;
  final Color color;
  final Color tickColor;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(begin: DsMotion.reduced(context) ? 1 : 0, end: 1),
    duration: DsMotion.of(context, DsDuration.draw),
    curve: DsMotion.standard,
    builder: (context, shown, logo) =>
        ClipRect(clipper: _FromLeft(shown), child: logo),
    child: BrandLogo(height: height, color: color, tickColor: tickColor),
  );
}

class _FromLeft extends CustomClipper<Rect> {
  const _FromLeft(this.shown);

  final double shown;

  @override
  Rect getClip(Size size) =>
      Rect.fromLTWH(0, 0, size.width * shown, size.height);

  @override
  bool shouldReclip(_FromLeft old) => old.shown != shown;
}
