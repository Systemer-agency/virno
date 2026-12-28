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

  /// A longer message scrolls inside the field.
  static const mostLines = 5;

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
        decoration: DsFieldStyle.bareDecoration(hint: hint),
      ),
    ),
  );
}
