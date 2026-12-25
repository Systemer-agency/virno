import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../fields/field_style.dart';

/// The single-line text editor over the current cell of a grid, used by
/// document table parts, the generic matrix (`MatrixGrid`) and the timesheet.
/// The grid owns the text ([controller]), the focus ([focusNode]) and the keys
/// ([onKey]: Enter, Tab, Esc and the arrows, with which the grid moves the
/// cell). The editor keeps the caret after the first typed character (on web
/// and desktop a field selects all on focus, so the next digit would replace
/// the first one), right-aligns numbers and, on touch, offers the on-screen
/// keyboard that suits the value.
///
/// The grid moves one [focusNode] from cell to cell. A field built over a node
/// that already has the focus is not notified, so it would have no input
/// connection with the browser: characters would arrive as bare keys, Backspace
/// and paste would do nothing, there would be no caret, and the on-screen
/// keyboard would close. Such a field is therefore told about its focus once it
/// is on screen ([GridEditorFocus.tellHeld]).
class GridCellEditor extends StatefulWidget {
  const GridCellEditor({
    super.key,
    required this.fieldKey,
    required this.controller,
    required this.focusNode,
    required this.onKey,
    this.hint,
    this.numeric = false,
    this.inCell = true,
    this.formatters = const [],
    this.keyboardType,
    this.textInputAction,
    this.onChanged,
    this.onSubmitted,
    this.onEditingComplete,
    this.groupId = EditableText,
  });

  /// The key of the text field (`grid-cell-editor`, `matrix-cell-input`).
  final Key fieldKey;
  final TextEditingController controller;
  final GridEditorFocus focusNode;

  /// The grid's key handler, which gets keys before the text field does.
  final FocusOnKeyEventCallback onKey;

  /// The placeholder of an empty value («ДД.ММ.РРРР»).
  final String? hint;

  /// A number: aligned to the right.
  final bool numeric;

  /// Whether the editor sits over the cell itself (no border, no padding).
  /// `false` means a separate line under the grid (the edit line of the
  /// matrix).
  final bool inCell;
  final List<TextInputFormatter> formatters;

  /// The screen keyboard of a finger (digits for a number or a date).
  final TextInputType? keyboardType;
  final TextInputAction? textInputAction;
  final ValueChanged<String>? onChanged;
  final ValueChanged<String>? onSubmitted;
  final VoidCallback? onEditingComplete;

  /// A click inside this group keeps the editor (the list under a
  /// reference cell).
  final Object groupId;

  @override
  State<GridCellEditor> createState() => _GridCellEditorState();
}

class _GridCellEditorState extends State<GridCellEditor> {
  @override
  void initState() {
    super.initState();
    if (!widget.focusNode.hasFocus) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.focusNode.tellHeld();
    });
  }

  @override
  Widget build(BuildContext context) => Focus(
    onKeyEvent: widget.onKey,
    child: TextField(
      key: widget.fieldKey,
      controller: widget.controller,
      focusNode: widget.focusNode,
      groupId: widget.groupId,
      onChanged: widget.onChanged,
      selectAllOnFocus: false,
      inputFormatters: widget.formatters,
      textAlign: widget.numeric ? TextAlign.right : TextAlign.left,
      keyboardType: widget.keyboardType,
      textInputAction: widget.textInputAction,
      onSubmitted: widget.onSubmitted,
      onEditingComplete: widget.onEditingComplete,
      decoration: widget.inCell
          ? DsFieldStyle.gridCellDecoration(hint: widget.hint)
          : DsFieldStyle.bareDecoration(hint: widget.hint),
    ),
  );
}

/// The focus node of a grid's editor: one node for all its cells, moved from
/// the field of one cell to the field of the next.
class GridEditorFocus extends FocusNode {
  GridEditorFocus({super.debugLabel});

  /// Makes a field that has just replaced another one over this node do what a
  /// field does when it gets the focus (show the caret, bring its line onto the
  /// screen) and request the page's text input.
  void tellHeld() {
    if (!hasFocus) return;
    notifyListeners();
    context?.findAncestorStateOfType<EditableTextState>()?.requestKeyboard();
  }
}
