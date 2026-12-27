// The helper of the program: a panel at the right edge of the window with an
// avatar that answers questions about the program and the books, its button on
// the top bar, and «Пояснити помилку» beside a refusal of the server.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/modules/slot.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/app_shell/shell_dock_area/shell_dock_area.dart';
import '../../shell/app_shell/shell_slots.dart';
import '../../shell/place_actions/place_slots.dart';
import 'helper_avatar/helper_avatar.dart';
import 'helper_chat.dart';
import 'helper_panel/helper_panel.dart';
import 'helper_screen.dart';

/// Ctrl+Shift+F1: F1 is the help, this is the one who knows it.
const helperKey = SingleActivator(
  LogicalKeyboardKey.f1,
  control: true,
  shift: true,
);

/// The panel «Помічник».
final helperDock = ShellDock(
  id: 'helper',
  label: 'Помічник',
  activator: helperKey,
  mark: ShellMark((_, size) => _HelperMark(size: size)),
  build: (_) => const HelperPanel(),
);

/// What the helper adds to the shell and to the refusals of the server.
final helperContributions = <Contribution>[
  shellDock.add(helperDock),
  shellTopBarAction.add(
    TopBarAction.openDock(helperDock, icon: DsIcons.question),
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

/// The face on the button of the panel: it blinks now and then, thinks while an
/// answer is on its way, and is glad of one that came with the panel closed. In
/// the header of the panel it is a sign and lies still: the panel has the avatar
/// itself.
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
    return HelperAvatar(
      size: size,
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
