// The helper of the program: a window in the corner of the page with an avatar
// that answers questions about the program and the books, its button in the
// corner of every page (on the top bar where the corner has none), and «Пояснити
// помилку» beside a refusal of the server.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/modules/slot.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/page_frame/compact_window.dart';
import '../../shell/app_shell/shell_dock_area/shell_dock_area.dart';
import '../../shell/app_shell/shell_slots.dart';
import '../../shell/place_actions/place_slots.dart';
import 'helper_avatar/helper_avatar.dart';
import 'helper_chat.dart';
import 'helper_corner/helper_corner.dart';
import 'helper_habits.dart';
import 'helper_panel/helper_panel.dart';
import 'helper_screen.dart';

/// Ctrl+Shift+F1: F1 is the help, this is the one who knows it.
const helperKey = SingleActivator(
  LogicalKeyboardKey.f1,
  control: true,
  shift: true,
);

/// The window «Помічник».
final helperDock = ShellDock(
  id: 'helper',
  label: 'Помічник',
  activator: helperKey,
  floating: true,
  mark: ShellMark((_, size) => _HelperMark(size: size)),
  build: (_) => const HelperPanel(),
);

/// What the helper adds to the shell and to the refusals of the server.
final helperContributions = <Contribution>[
  shellDock.add(helperDock),
  shellTopBarAction.add(
    TopBarAction.openDock(
      helperDock,
      icon: DsIcons.question,
      onPage: (context, ref) =>
          HelperCorner.fitsIn(MediaQuery.sizeOf(context)) &&
          !ref.watch(helperHabitsProvider.select((h) => h.hidden)),
    ),
  ),
  shellCorner.add(
    ShellCorner(
      id: 'helper',
      onPhone: true,
      build: (_) => HelperCorner(dock: helperDock.id),
    ),
  ),
  refusalPlace.add(
    PlaceAction(
      id: 'helper_explain',
      label: 'Пояснити помилку',
      icon: DsIcons.question,
      run: (action) {
        final question = explainRefusal(action.place);
        final chat = action.ref.read(helperChatProvider.notifier);
        if (!ShellDockArea.open(action.context, helperDock.id)) return;
        unawaited(chat.ask(question));
      },
    ),
  ),
];

/// The face on the button of the panel: it thinks while an answer is on its way,
/// and is glad of one that came with the panel closed. It lies still in the
/// header of the panel, which has the avatar itself, and while the avatar is at
/// the edge of the page: one of them moves, not two.
class _HelperMark extends ConsumerWidget {
  const _HelperMark({required this.size});

  final double size;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (size < ShellMark.buttonSize) {
      return HelperAvatar(size: size, still: true);
    }
    final thinks = ref.watch(helperChatProvider.select((c) => c.thinking));
    final news = ref.watch(helperNewsProvider);
    final hidden = ref.watch(helperHabitsProvider.select((h) => h.hidden));
    return HelperAvatar(
      size: size,
      still: !hidden && !CompactWindow.of(context),
      mood: thinks
          ? AvatarMood.thinking
          : switch (news) {
              ChatAnswer() => AvatarMood.pleased,
              ChatFailure() => AvatarMood.concerned,
              ChatQuestion() || null => AvatarMood.calm,
            },
    );
  }
}
