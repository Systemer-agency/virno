import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// The busy indicator of a page, a panel or a dialog: a thin line that always
/// takes its [height], busy or not, so the content under it never jumps when a
/// request starts or ends.
///
/// With [fade] the line fades in and out ([DsDuration.dataIn]), for a quiet
/// sign over data that stays on screen while it is read again (a list
/// reloading). A short reload is then barely visible instead of flashing; with
/// «less motion» the line appears immediately.
class BusyBar extends StatelessWidget {
  const BusyBar({super.key, required this.busy, this.fade = false});

  final bool busy;

  /// Fades in and out instead of appearing and disappearing immediately.
  final bool fade;

  /// The space the bar reserves.
  static const double height = DsSpace.xxs;

  /// The line of a busy bar (also for a harness: it is there while busy).
  static const lineKey = Key('busy-bar-line');

  @override
  Widget build(BuildContext context) {
    const line = LinearProgressIndicator(
      key: lineKey,
      minHeight: height,
      semanticsLabel: 'Виконується',
    );
    if (!fade) {
      return SizedBox(height: height, child: busy ? line : null);
    }
    final duration = DsMotion.of(context, DsDuration.dataIn);
    return SizedBox(
      height: height,
      child: AnimatedSwitcher(
        duration: duration,
        switchInCurve: DsMotion.standard,
        switchOutCurve: DsMotion.exitReverse,
        child: busy ? line : const SizedBox(key: ValueKey('busy-bar-idle')),
      ),
    );
  }
}
