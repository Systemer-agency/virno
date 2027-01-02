import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/compact_window.dart';
import '../../../shell/app_shell/shell_dock_area/shell_dock_area.dart';
import '../helper_avatar/helper_avatar.dart';
import '../helper_habits.dart';

/// The head of the window of the helper: its face, what it is doing in words
/// (read aloud when they change), and the buttons of the window.
class HelperHeader extends StatelessWidget {
  const HelperHeader({
    super.key,
    required this.mood,
    this.sign,
    required this.words,
    this.history = false,
    this.onHistory,
    this.onClear,
  });

  final AvatarMood mood;
  final AvatarSign? sign;
  final String words;

  /// The earlier conversations are shown.
  final bool history;
  final VoidCallback? onHistory;
  final VoidCallback? onClear;

  static const _face = 96.0;
  static const _smallFace = 72.0;

  /// The head lies inside the window, and its corners follow those of the window.
  static const _inset = DsSpace.sm;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(_inset, _inset, _inset, 0),
    child: DsPageGround(
      section: DsSectionScope.of(context),
      child: Builder(builder: _head),
    ),
  );

  Widget _head(BuildContext context) {
    final clear = onClear;
    final talks = onHistory;
    return Material(
      key: const Key('helper-head'),
      color: DsSectionScope.markOf(context),
      borderRadius: BorderRadius.circular(
        DsShape.of(context).radiusDialog - _inset,
      ),
      clipBehavior: Clip.antiAlias,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          const SizedBox(width: DsSpace.md),
          HelperAvatar(
            size: CompactWindow.of(context) ? _smallFace : _face,
            mood: mood,
            sign: sign,
            disc: false,
          ),
          const SizedBox(width: DsSpace.md),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [
                    if (clear != null)
                      keyedAction(
                        Tooltip(
                          message: 'Нова розмова',
                          child: TextButton(
                            key: const Key('helper-clear'),
                            onPressed: clear,
                            child: const Text('Нова'),
                          ),
                        ),
                      ),
                    if (talks != null)
                      ToolbarIconButton(
                        key: const Key('helper-talks'),
                        icon: DsIcons.history,
                        tooltip: history ? 'До розмови' : 'Історія розмов',
                        onPressed: talks,
                      ),
                    const _Habits(),
                    ToolbarIconButton(
                      key: const Key('helper-close'),
                      icon: DsIcons.close,
                      tooltip: 'Закрити помічника',
                      onPressed: () => ShellDockArea.close(context),
                    ),
                  ],
                ),
                Text('Помічник', style: DsText.headline(context)),
                Padding(
                  padding: const EdgeInsets.only(
                    right: DsSpace.md,
                    bottom: DsSpace.lg,
                  ),
                  child: Semantics(
                    liveRegion: true,
                    child: Text(
                      words,
                      key: const Key('helper-words'),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: DsText.caption(context),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// The menu of the helper: whether its button is on the page, and how much it
/// says first.
class _Habits extends ConsumerWidget {
  const _Habits();

  void _menu(BuildContext context, WidgetRef ref) {
    final button = context.findRenderObject()! as RenderBox;
    final habits = ref.read(helperHabitsProvider);
    final change = ref.read(helperHabitsProvider.notifier);
    unawaited(
      showEntryMenu(
        context,
        position: button.localToGlobal(button.size.bottomLeft(Offset.zero)),
        entries: [
          ActionMenuEntry(
            id: 'helper_habit_edge',
            label: habits.hidden
                ? 'Показувати кнопку на сторінці'
                : 'Сховати кнопку зі сторінки',
            icon: habits.hidden ? DsIcons.show : DsIcons.hide,
            onPressed: () => change.hide(hidden: !habits.hidden),
          ),
          if (!habits.hidden)
            for (final level in HelperLevel.values)
              ActionMenuEntry(
                id: 'helper_level_${level.name}',
                label: level.label,
                icon: habits.level == level ? DsIcons.tick : null,
                onPressed: () => change.speak(level),
              ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) => Builder(
    builder: (context) => ToolbarIconButton(
      key: const Key('helper-habits'),
      icon: DsIcons.moreVertical,
      tooltip: 'Поведінка помічника',
      onPressed: () => _menu(context, ref),
    ),
  );
}
