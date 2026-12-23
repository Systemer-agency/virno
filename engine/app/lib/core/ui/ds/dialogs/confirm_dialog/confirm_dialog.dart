// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../app_dialog/app_dialog.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../../app_dialog/app_dialog.dart';
import '../app_dialog/app_dialog.dart';

/// Asks a yes/no question: [title], the explanation [message] (or richer
/// [content]), «Скасувати» and the confirming [confirmLabel] button.
///
/// The confirming button has the focus: Enter confirms, Esc cancels, as in BAS.
/// With [destructive] (the action removes data or lifts a protection, «Яку
/// кнопку взяти», rule 4) the confirming button is a `DangerButton` and is
/// **not** the default: «Скасувати» has the focus, so Enter cancels, and the
/// user reaches the red button deliberately (Tab, →).
///
/// Returns `true` only when confirmed. [key] is on the dialog, [confirmKey] /
/// [cancelKey] on its buttons. Semantics: `dialog:confirm`, the buttons
/// `action:dismiss` and `action:<confirmKey>` (`action:confirm-ok`).
/// [pageBound] is as in `showAppDialog`.
Future<bool> showConfirmDialog(
  BuildContext context, {
  Key? key,
  required String title,
  String? message,
  Widget? content,
  required String confirmLabel,
  String? cancelLabel,
  bool destructive = false,
  Key? confirmKey,
  Key? cancelKey,
  DialogSize size = DialogSize.medium,
  bool pageBound = true,
}) async {
  assert(message != null || content != null, 'say what is being confirmed');
  final ok = await showAppDialog<bool>(
    context,
    pageBound: pageBound,
    builder: (_) => ConfirmDialog(
      key: key,
      title: title,
      message: message,
      content: content,
      confirmLabel: confirmLabel,
      cancelLabel: cancelLabel,
      destructive: destructive,
      confirmKey: confirmKey,
      cancelKey: cancelKey,
      size: size,
    ),
  );
  return ok ?? false;
}

/// Content of [showConfirmDialog].
class ConfirmDialog extends StatelessWidget {
  const ConfirmDialog({
    Key? key,
    required this.title,
    this.message,
    this.content,
    required this.confirmLabel,
    this.cancelLabel,
    this.destructive = false,
    this.confirmKey,
    this.cancelKey,
    this.size = DialogSize.medium,
  }) : _key = key;

  final Key? _key;
  final String title;
  final String? message;
  final Widget? content;
  final String confirmLabel;
  final String? cancelLabel;
  final bool destructive;
  final Key? confirmKey;
  final Key? cancelKey;
  final DialogSize size;

  @override
  Widget build(BuildContext context) {
    void confirm() => Navigator.of(context).pop(true);
    final label = Text(confirmLabel);
    final okKey = confirmKey ?? const Key('confirm-ok');
    return AppDialog(
      key: _key,
      semanticsId: 'confirm',
      // A yes/no question: a window in the middle on a phone too.
      alert: true,
      title: title,
      size: size,
      dismissLabel: cancelLabel,
      dismissKey: cancelKey,
      dismissResult: false,
      // A destructive action is never the default: «Скасувати» has the
      // focus, Enter refuses, the red button is reached with Tab / →.
      dismissAutofocus: destructive,
      // Ctrl+Enter confirms a question, never a destructive one.
      primary: destructive
          ? DialogPrimary.dangerous(
              key: okKey,
              onPressed: confirm,
              label: label,
            )
          : DialogPrimary.button(
              key: okKey,
              autofocus: true,
              onPressed: confirm,
              label: label,
            ),
      child: content ?? Text(message!, key: const Key('confirm-message')),
    );
  }
}
