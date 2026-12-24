import 'package:material_ui/material_ui.dart';

import '../tokens/ds_tokens.dart';

/// The line of the accent of a section under the title of its page: strongest
/// under the title and gone towards the middle of the page. It is painted over
/// the hairline of the title bar and takes no room.
@immutable
class DsAccentLine extends Decoration {
  const DsAccentLine(this.color);

  final Color color;

  /// The thickness of the line and the share of the page it fades over.
  static const double weight = DsSpace.xxs;
  static const double reach = 0.5;

  @override
  BoxPainter createBoxPainter([VoidCallback? onChanged]) =>
      _AccentLinePainter(color);

  @override
  bool operator ==(Object other) =>
      other is DsAccentLine && other.color == color;

  @override
  int get hashCode => color.hashCode;
}

class _AccentLinePainter extends BoxPainter {
  _AccentLinePainter(this.color);

  final Color color;

  @override
  void paint(Canvas canvas, Offset offset, ImageConfiguration configuration) {
    final size = configuration.size;
    if (size == null) return;
    final line = Rect.fromLTWH(
      offset.dx,
      offset.dy + size.height - DsAccentLine.weight,
      size.width * DsAccentLine.reach,
      DsAccentLine.weight,
    );
    canvas.drawRect(
      line,
      Paint()
        ..shader = LinearGradient(colors: [color, color.withValues(alpha: 0)])
            .createShader(line),
    );
  }
}
