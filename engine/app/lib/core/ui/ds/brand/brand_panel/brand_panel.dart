import 'package:material_ui/material_ui.dart';

import '../../status/check_mark/check_mark.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';

/// The program's own side of a window where nobody has signed in yet: the green
/// band of the identity with a large white check mark, which is written once, a
/// [title], a [text] and a few [points] under even lines. Nothing else moves;
/// with system animations off the mark is there at once.
class BrandPanel extends StatelessWidget {
  const BrandPanel({
    super.key,
    required this.title,
    required this.text,
    this.points = const [],
  });

  final String title;
  final String text;
  final List<String> points;

  static const double _markHeight = 168;
  static const double _textWidth = 460;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final ink = colors.onBrandGround;
    final line = BorderSide(color: ink);
    return ColoredBox(
      color: colors.brandGround,
      child: Align(
        alignment: Alignment.centerLeft,
        child: SingleChildScrollView(
          padding: const EdgeInsets.symmetric(
            horizontal: DsSpace.xxl * 3,
            vertical: DsSpace.xxl * 2,
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: _textWidth),
            child: DefaultTextStyle.merge(
              style: TextStyle(
                color: ink,
                fontSize: DsFontSize.reading,
                height: 1.5,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  ExcludeSemantics(
                    child: CheckMark(
                      size: _markHeight,
                      writes: true,
                      color: colors.brandGroundCheck,
                    ),
                  ),
                  const SizedBox(height: DsSpace.xxl * 2),
                  Text(
                    title,
                    style: DsText.display(context).copyWith(color: ink),
                  ),
                  const SizedBox(height: DsSpace.lg),
                  Text(text),
                  const SizedBox(height: DsSpace.xxl),
                  for (final (i, point) in points.indexed)
                    DecoratedBox(
                      decoration: BoxDecoration(
                        border: Border(
                          top: i == 0
                              ? line.copyWith(width: DsLine.block)
                              : line,
                        ),
                      ),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          vertical: DsSpace.lg,
                        ),
                        child: SizedBox(
                          width: double.infinity,
                          child: Text(point),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
