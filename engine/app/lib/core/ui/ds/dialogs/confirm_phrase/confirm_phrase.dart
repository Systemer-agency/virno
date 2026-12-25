import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../feedback/snack/snack.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';

/// The text the user retypes to confirm a dangerous action: the name of the
/// database to delete, restore from a copy or reset. A long name like «Демо:
/// ТОВ «Приклад Трейд» (торгівля)» is copied rather than retyped by eye
/// («Діалоги», «Текст, який треба переписати»).
///
/// First comes [lead], which says what to do («Щоб підтвердити, введіть назву
/// бази:»), then [phrase] as a sample that the mouse can select
/// ([SelectableText]) and «Копіювати», reached with Tab. «Копіювати» puts the
/// phrase on the clipboard, shows [copiedMessage] in a snack bar and calls
/// [onCopied]: the dialog returns the focus to its field, so Ctrl+V and Enter
/// complete the confirmation without the mouse.
///
/// Keys: `confirm-phrase` (the sample), `confirm-phrase-copy` (the button);
/// semantics: `status:confirm-phrase`, `action:confirm-phrase-copy`.
class DsConfirmPhrase extends StatefulWidget {
  const DsConfirmPhrase({
    super.key,
    required this.lead,
    required this.phrase,
    this.copiedMessage = 'Скопійовано',
    this.onCopied,
  });

  final String lead;

  /// The text to retype, exactly as the check compares it.
  final String phrase;

  /// The snack bar after «Копіювати»: «Назву скопійовано».
  final String copiedMessage;

  /// After the phrase is in the clipboard.
  final VoidCallback? onCopied;

  @override
  State<DsConfirmPhrase> createState() => _DsConfirmPhraseState();
}

class _DsConfirmPhraseState extends State<DsConfirmPhrase> {
  /// The sample is selected with the mouse, but Tab passes it: the stop
  /// after the field is «Копіювати».
  final _sampleFocus = FocusNode(skipTraversal: true);

  @override
  void dispose() {
    _sampleFocus.dispose();
    super.dispose();
  }

  Future<void> _copy() async {
    await Clipboard.setData(ClipboardData(text: widget.phrase));
    if (!mounted) return;
    showSnack(context, widget.copiedMessage);
    widget.onCopied?.call();
  }

  @override
  Widget build(BuildContext context) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(widget.lead),
      const SizedBox(height: DsSpace.xs),
      Row(
        children: [
          Flexible(
            child: withSemanticsId(
              'status:confirm-phrase',
              SelectableText(
                widget.phrase,
                key: const Key('confirm-phrase'),
                focusNode: _sampleFocus,
                semanticsLabel: widget.phrase,
                style: DsText.strong(context),
              ),
            ),
          ),
          const SizedBox(width: DsSpace.sm),
          withSemanticsId(
            'action:confirm-phrase-copy',
            TextButton.icon(
              key: const Key('confirm-phrase-copy'),
              onPressed: () => unawaited(_copy()),
              icon: const Icon(DsIcons.copy),
              label: const Text('Копіювати'),
            ),
          ),
        ],
      ),
    ],
  );
}
