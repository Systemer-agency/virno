import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../semantics_id.dart';
import '../field_style.dart';

/// The field of a message in a conversation: it grows with the text up to
/// [mostLines] lines. Enter sends the message, Shift+Enter starts a new line.
class DsMessageField extends StatelessWidget {
  const DsMessageField({
    super.key,
    required this.id,
    required this.controller,
    required this.onSend,
    this.focusNode,
    this.hint,
    this.autofocus = false,
    this.longest,
    this.frameless = false,
  });

  /// The name of the field in the semantics tree (`field:<id>`).
  final String id;
  final TextEditingController controller;
  final FocusNode? focusNode;
  final String? hint;
  final bool autofocus;

  /// The most characters the field takes; `null` for no limit.
  final int? longest;
  final VoidCallback onSend;

  /// Without a box of its own: the field stands in the box of its message, with
  /// the files and the buttons of it.
  final bool frameless;

  /// A longer message scrolls inside the field.
  static const mostLines = 6;

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.enter): onSend,
      const SingleActivator(LogicalKeyboardKey.numpadEnter): onSend,
    },
    child: withSemanticsId(
      'field:$id',
      TextField(
        controller: controller,
        focusNode: focusNode,
        autofocus: autofocus,
        minLines: 1,
        maxLines: mostLines,
        textInputAction: TextInputAction.newline,
        inputFormatters: [
          if (longest case final longest?)
            LengthLimitingTextInputFormatter(longest),
        ],
        decoration: frameless
            ? DsFieldStyle.gridCellDecoration(hint: hint)
            : DsFieldStyle.bareDecoration(hint: hint),
      ),
    ),
  );
}
