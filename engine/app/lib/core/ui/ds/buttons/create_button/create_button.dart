// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../button_style.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../icons/ds_icons.dart';
import '../button_style.dart';
import '../key_label/key_label.dart';

/// The «Створити (Ins)» button of a journal or list, with the same look
/// everywhere: filled, «+». [label] names a particular object where several are
/// offered («Створити договір»); `AppCommands.withKey` adds the key to it,
/// except in the touch mode.
class CreateButton extends StatelessWidget {
  const CreateButton({
    Key? key,
    required this.onPressed,
    this.label = 'Створити',
    this.shortcut = AppCommands.create,
    this.kind = DsButtonKind.filled,
  }) : _key = key;

  final Key? _key;
  final VoidCallback? onPressed;

  /// Without the key: «Створити», «Новий рядок».
  final String label;

  /// The keyboard shortcut (Ins); `null` for a button without one.
  final SingleActivator? shortcut;

  /// [DsButtonKind.outlined] where creating is not the main action of the
  /// place (a panel inside a card, an empty picker).
  final DsButtonKind kind;

  @override
  Widget build(BuildContext context) => dsButton(
    kind: kind,
    key: _key,
    onPressed: onPressed,
    icon: const Icon(DsIcons.add),
    label: KeyLabel(AppCommands.withKey(context, label, shortcut)),
  );
}
