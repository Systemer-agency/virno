// The key of [AppSegmented] goes to the SegmentedButton it builds, so tests
// find the Material widget by `Key(…)`.
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../../input_mode/input_mode.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_ground.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../app_tab_bar/app_tab_bar.dart';

/// One choice of an [AppSegmented].
class AppSegment<T> {
  const AppSegment(this.value, this.label, {this.key, this.icon, this.tooltip});

  final T value;
  final String label;

  /// Key of the segment's label (tests tap it); with a text key the
  /// segment is `tab:<key>` in the semantics tree.
  final Key? key;
  final IconData? icon;
  final String? tooltip;
}

/// A switch between a few modes or filters of the same list («Форми / Журнал
/// подань», «Усі / Чернетки / Проведені»): the system segmented button, without
/// the check mark: the chosen one is a tile on a quiet track. It is white on a
/// sheet, and a block of ink on the colour of a page. To switch the whole content of a
/// page, use tabs ([AppTabBar]).
///
/// The [key] goes to the `SegmentedButton` itself; `onChanged: null` disables
/// it. Under a finger ([InputMode.touch]) every segment is a target at least
/// [DsSize.touchTarget] high around the same switch (otherwise «Мої · Усі» of
/// «Нещодавні» would be 32 px).
class AppSegmented<T> extends StatelessWidget {
  const AppSegmented({
    Key? key,
    required this.segments,
    required this.selected,
    required this.onChanged,
  }) : _key = key;

  final Key? _key;
  final List<AppSegment<T>> segments;
  final T selected;
  final ValueChanged<T>? onChanged;

  /// Whether a segment can be chosen ([onChanged] is set). A plain `bool`,
  /// so code that does not know [T] (a test harness) can read it.
  bool get isEnabled => onChanged != null;

  /// Between the track and the tile on it.
  static const double _inset = DsSpace.xs;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shape = DsShape.of(context);
    final ink =
        shape.outlined || Theme.of(context).extension<DsGround>() != null;
    final radius = BorderRadius.circular(shape.radiusControl);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: shape.outlined ? scheme.surface : scheme.secondaryContainer,
        borderRadius: radius,
        border: Border.fromBorderSide(shape.tileSide(scheme)),
      ),
      child: ClipRRect(
        borderRadius: radius,
        child: _buttons(
          context,
          chip: !isEnabled
              ? scheme.surface.withValues(alpha: 0)
              : ink
              ? scheme.primary
              : scheme.surface,
          ofChip: ink && isEnabled ? scheme.onPrimary : null,
          radius: BorderRadius.circular(
            math.max(0, shape.radiusControl - _inset),
          ),
        ),
      ),
    );
  }

  Widget _buttons(
    BuildContext context, {
    required Color chip,
    required Color? ofChip,
    required BorderRadius radius,
  }) => SegmentedButton<T>(
    key: _key,
    showSelectedIcon: false,
    style: InputModeScope.of(context) == InputMode.touch
        // The padded target is 48 px less the density: the standard one.
        ? const ButtonStyle(
            tapTargetSize: MaterialTapTargetSize.padded,
            visualDensity: VisualDensity.standard,
          )
        : null,
    segments: [
      for (final s in segments)
        ButtonSegment<T>(
          value: s.value,
          // The identifier of the segment: `tab:<key>` for a keyed one, else
          // `option:<value>`; not a container, since it belongs to the button
          // itself.
          label: Semantics(
            identifier: keyedId('tab', s.key) ?? optionIdOf(s.value) ?? '',
            child: SegmentChip(
              fill: s.value == selected ? chip : null,
              color: s.value == selected ? ofChip : null,
              radius: radius,
              icon: s.icon,
              child: Text(s.label, key: s.key),
            ),
          ),
          tooltip: s.tooltip,
        ),
    ],
    selected: {selected},
    onSelectionChanged: onChanged == null ? null : (s) => onChanged!(s.first),
  );
}

/// A segment on the track: the chosen one has the tile ([fill]).
class SegmentChip extends StatelessWidget {
  const SegmentChip({
    super.key,
    required this.fill,
    required this.color,
    required this.radius,
    required this.icon,
    required this.child,
  });

  final Color? fill;

  /// Of the text on the tile; `null` is that of the switch.
  final Color? color;
  final BorderRadius radius;
  final IconData? icon;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final sign = icon;
    return Padding(
      padding: const EdgeInsets.all(AppSegmented._inset),
      child: AnimatedContainer(
        duration: DsMotion.of(context, DsDuration.tab),
        curve: DsMotion.standard,
        height: DsSize.button - 2 * AppSegmented._inset,
        padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
        decoration: BoxDecoration(color: fill, borderRadius: radius),
        alignment: Alignment.center,
        child: IconTheme.merge(
          data: IconThemeData(color: color),
          child: DefaultTextStyle.merge(
            style: TextStyle(color: color),
            child: sign == null
                ? child
                : Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(sign),
                      const SizedBox(width: DsSpace.md),
                      Flexible(child: child),
                    ],
                  ),
          ),
        ),
      ),
    );
  }
}
