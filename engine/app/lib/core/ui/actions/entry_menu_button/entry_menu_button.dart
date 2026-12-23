import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../ds/ds.dart';
import '../action_menu/action_menu.dart';

/// A button with a label and «▾» that opens the menu of its [entries] under
/// itself: «На підставі ▾» of a document form. The entries are like those of
/// «⋮» (`ActionMenuEntry`: `Key(id)`, `action:<id>`, a reason under a disabled
/// one, a submenu). The menu is a popup navigable by keyboard ([showEntryMenu]:
/// ↓ onto the first entry, Enter, Esc), opened by a click, a touch or, through
/// the screen's key, [EntryMenuButtonState.open].
///
/// The button is disabled with [disabledReason] in its tooltip, or when no
/// entry can be chosen; its key is `Key(id)` and its semantics identifier
/// `action:<id>`.
class EntryMenuButton extends StatefulWidget {
  const EntryMenuButton({
    super.key,
    required this.id,
    required this.label,
    required this.entries,
    this.icon,
    this.tooltip,
    this.disabledReason,
    this.focusNode,
  });

  final String id;
  final String label;
  final IconData? icon;
  final List<ActionMenuEntry> entries;

  /// The tooltip of an available button: the label with its key
  /// («Ввести на підставі (Alt+B)», `AppCommands.withKey`).
  final String? tooltip;

  /// Why the button is unavailable; `null` means it is available while an entry
  /// can be chosen.
  final String? disabledReason;

  /// The focus of the button, for a place that puts the keyboard on it
  /// («Створити на підставі…» of the empty «Пов'язані документи»).
  final FocusNode? focusNode;

  @override
  State<EntryMenuButton> createState() => EntryMenuButtonState();
}

class EntryMenuButtonState extends State<EntryMenuButton> {
  bool get _enabled =>
      widget.disabledReason == null && widget.entries.any((e) => e.enabled);

  /// Opens the menu under the button (the screen's key opens it too); an
  /// unavailable button opens nothing.
  Future<void> open() async {
    if (!_enabled) return;
    final box = context.findRenderObject() as RenderBox?;
    if (box == null || !box.hasSize) return;
    await showEntryMenu(
      context,
      position: entryMenuAnchor(context, box),
      entries: widget.entries,
    );
  }

  @override
  Widget build(BuildContext context) {
    final enabled = _enabled;
    final tip = enabled ? widget.tooltip : widget.disabledReason;
    final label = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(widget.label),
        const Icon(Icons.arrow_drop_down, size: DsSize.dropdownIcon),
      ],
    );
    final icon = widget.icon;
    final onPressed = enabled ? () => unawaited(open()) : null;
    Widget button = icon == null
        ? OutlinedButton(
            key: Key(widget.id),
            focusNode: widget.focusNode,
            onPressed: onPressed,
            child: label,
          )
        : OutlinedButton.icon(
            key: Key(widget.id),
            focusNode: widget.focusNode,
            onPressed: onPressed,
            icon: Icon(icon),
            label: label,
          );
    if (tip != null && tip.isNotEmpty) {
      button = Tooltip(message: tip, child: button);
    }
    return withSemanticsId('action:${widget.id}', button);
  }
}

/// Where the menu of the button [box] opens: under it, along the edge nearer
/// the middle of the window (the left edge for a button in the left half, the
/// right one in the right half, since a popup at a point in the right half
/// grows to the left). Anchored at the bottom left of a button at the right end
/// of a title bar, the menu would appear beside it, to the left.
Offset entryMenuAnchor(BuildContext context, RenderBox box) {
  final rect = box.localToGlobal(Offset.zero) & box.size;
  return rect.center.dx > MediaQuery.sizeOf(context).width / 2
      ? rect.bottomRight
      : rect.bottomLeft;
}
