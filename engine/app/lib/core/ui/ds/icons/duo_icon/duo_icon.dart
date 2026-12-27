import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_colors.dart';
import '../ds_icons.dart';

/// An icon of a place of the program (a section, a block, an empty list) in its
/// two layers: the light that falls on its body at the angle of the check mark
/// ([DsIcons.lightOf]), and the line of ink over it. An icon without a body is its
/// line alone. A button shows the line alone too (`Icon`), so a place is told from
/// a command.
class DuoIcon extends StatelessWidget {
  const DuoIcon(
    this.icon, {
    super.key,
    required this.size,
    this.color,
    this.light,
  });

  final IconData icon;
  final double size;

  /// The line; `null` for the ink of the theme.
  final Color? color;

  /// The light; `null` for the one of a sheet ([DsColors.iconLight]).
  final Color? light;

  @override
  Widget build(BuildContext context) {
    final line = Icon(
      icon,
      size: size,
      color: color ?? Theme.of(context).colorScheme.onSurface,
    );
    final body = DsIcons.lightOf(icon);
    if (body == null) return line;
    return Stack(
      alignment: Alignment.center,
      children: [
        Icon(body, size: size, color: light ?? DsColors.of(context).iconLight),
        line,
      ],
    );
  }
}
