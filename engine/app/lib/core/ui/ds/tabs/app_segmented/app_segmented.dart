// The key of [AppSegmented] goes to the SegmentedButton it builds, so tests
// find the Material widget by `Key(…)`.
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../../input_mode/input_mode.dart';
import '../../semantics_id.dart';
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
/// the check mark (the fill shows the choice). To switch the whole content of a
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

  @override
  Widget build(BuildContext context) => SegmentedButton<T>(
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
            child: Text(s.label, key: s.key),
          ),
          icon: s.icon == null ? null : Icon(s.icon),
          tooltip: s.tooltip,
        ),
    ],
    selected: {selected},
    onSelectionChanged: onChanged == null ? null : (s) => onChanged!(s.first),
  );
}
