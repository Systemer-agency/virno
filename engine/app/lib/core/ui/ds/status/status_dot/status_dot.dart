import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tone.dart';
import '../status_style.dart';

/// A status as a coloured dot with a tooltip: the connection indicator of
/// the side panel.
class StatusDot extends StatelessWidget {
  const StatusDot({
    super.key,
    required this.tone,
    required this.tooltip,
    this.color,
  });

  final StatusTone tone;
  final String tooltip;

  /// The colour instead of that of the [tone] (on the ink of the side panel).
  final Color? color;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: tooltip,
    child: Container(
      width: DsStatus.dot,
      height: DsStatus.dot,
      decoration: BoxDecoration(
        color: color ?? Theme.of(context).colorScheme.toneColor(tone),
        shape: BoxShape.circle,
      ),
    ),
  );
}
