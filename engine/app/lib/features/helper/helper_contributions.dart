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

/// The face on the button of the panel: it thinks while an answer is on its
/// way, so the person sees it with the panel closed too.
class _HelperMark extends ConsumerWidget {
  const _HelperMark({required this.size});

  final double size;

  @override
  Widget build(BuildContext context, WidgetRef ref) => HelperAvatar(
    size: size,
    still: true,
    mood: ref.watch(helperChatProvider.select((c) => c.thinking))
        ? AvatarMood.thinking
        : AvatarMood.calm,
  );
}
