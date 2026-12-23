// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../button_style.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../busy_button/busy_button.dart';

/// The «Сформувати (Ctrl+Enter)» button of a report or form: filled, ▶, with a
/// spinner while [busy]. `AppCommands.withKey` adds the key to [label], except
/// in the touch mode.
class GenerateButton extends StatelessWidget {
  const GenerateButton({
    Key? key,
    required this.onPressed,
    this.busy = false,
    this.label = 'Сформувати',
    this.shortcut = AppCommands.submit,
  }) : _key = key;

  final Key? _key;
  final VoidCallback? onPressed;
  final bool busy;

  /// Without the key.
  final String label;

  /// The keyboard shortcut (Ctrl+Enter); `null` for a button without one.
  final SingleActivator? shortcut;

  @override
  Widget build(BuildContext context) => BusyButton(
    key: _key,
    busy: busy,
    onPressed: onPressed,
    icon: Icons.play_arrow,
    label: Text(AppCommands.withKey(context, label, shortcut)),
  );
}
