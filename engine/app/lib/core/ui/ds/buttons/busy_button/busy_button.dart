// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../button_style.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';
import '../button_style.dart';

/// A button's progress mark: a small spinner the size of a button icon, so a
/// busy button keeps its size.
class DsSpinner extends StatelessWidget {
  const DsSpinner({super.key, this.size = DsSize.iconMd});

  final double size;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: size,
    child: const CircularProgressIndicator(strokeWidth: 2),
  );
}

/// A button whose action takes a while (a print, a file check, a run). While
/// [busy] it is disabled and its icon turns into a [DsSpinner] in place,
/// without shifting the toolbar.
class BusyButton extends StatelessWidget {
  const BusyButton({
    Key? key,
    required this.busy,
    required this.onPressed,
    required this.icon,
    required this.label,
    this.kind = DsButtonKind.filled,
    this.autofocus = false,
    this.focusNode,
  }) : _key = key;

  final Key? _key;
  final bool busy;
  final VoidCallback? onPressed;
  final IconData icon;
  final Widget label;
  final DsButtonKind kind;
  final bool autofocus;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) => dsButton(
    kind: kind,
    key: _key,
    onPressed: busy ? null : onPressed,
    label: label,
    icon: busy ? const DsSpinner() : Icon(icon),
    autofocus: autofocus,
    focusNode: focusNode,
  );
}
