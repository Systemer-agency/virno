// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../button_style.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../button_style.dart';

/// A destructive action: delete, reset, clear, unpost, mark for deletion,
/// reopen a closed period, lift a protection. It is always in the error
/// colours, so the accountant sees the danger before the click.
///
/// The final confirmation in a dialog is [DangerButton] (filled); the command
/// on a page or a toolbar that leads to that dialog is [DangerButton.outlined];
/// a minor removal in a list is [DangerButton.text].
class DangerButton extends StatelessWidget {
  const DangerButton({
    Key? key,
    required this.onPressed,
    required this.label,
    this.icon,
    this.autofocus = false,
    this.focusNode,
  }) : kind = DsButtonKind.filled,
       _key = key;

  const DangerButton.outlined({
    Key? key,
    required this.onPressed,
    required this.label,
    this.icon,
    this.autofocus = false,
    this.focusNode,
  }) : kind = DsButtonKind.outlined,
       _key = key;

  const DangerButton.text({
    Key? key,
    required this.onPressed,
    required this.label,
    this.icon,
    this.autofocus = false,
    this.focusNode,
  }) : kind = DsButtonKind.text,
       _key = key;

  final Key? _key;
  final DsButtonKind kind;
  final VoidCallback? onPressed;
  final Widget label;
  final IconData? icon;
  final bool autofocus;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) => dsButton(
    kind: kind,
    key: _key,
    onPressed: onPressed,
    label: label,
    icon: icon == null ? null : Icon(icon),
    style: DsButtonStyle.danger(Theme.of(context).colorScheme, kind),
    autofocus: autofocus,
    focusNode: focusNode,
  );
}
