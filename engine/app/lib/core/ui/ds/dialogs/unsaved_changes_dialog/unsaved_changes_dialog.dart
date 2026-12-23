// The key goes to the Material widget this component builds, so tests find that
// widget by `Key(…)` (see `../app_dialog/app_dialog.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../app_dialog/app_dialog.dart';
import '../../semantics_id.dart';
import '../app_dialog/app_dialog.dart';
import '../../../actions/app_commands.dart';

/// The answer of [showUnsavedChangesDialog]; `null` means stay on the form.
enum UnsavedChoice {
  /// Save the changes, then leave.
  save,

  /// Leave without saving.
  discard,
}

/// Asks «Закрити …?» before a form with unsaved changes goes away (Esc,
/// «Закрити», a link, the browser «Назад»), as BAS asks (Так / Ні / Скасувати):
/// * «Продовжити редагування»: stay (also Esc), returns `null`;
/// * «Закрити без запису»: [UnsavedChoice.discard];
/// * «Записати і закрити»: [UnsavedChoice.save]; it has the focus, so Enter
///   saves. Ctrl+S does the same: it saves from anywhere in a form, also right
///   after Esc of the form has asked this question (Enter in a cell, Esc,
///   Ctrl+S: the key must not be lost and leave the document unsaved). It is
///   not offered when [canSave] is `false` (a locked period): the focus is then
///   on «Продовжити редагування», and Ctrl+S does nothing.
///
/// [keyPrefix] names the keys: `<prefix>-dialog`, `<prefix>-stay`,
/// `<prefix>-discard`, `<prefix>-save`; semantics: `dialog:unsaved`,
/// `action:dismiss`, `action:<prefix>-discard`, `action:<prefix>-save`. It is
/// not page-bound, since its answer decides whether the page changes; for the
/// same reason it is not a layer of «Назад» of the browser (`backLayer`).
Future<UnsavedChoice?> showUnsavedChangesDialog(
  BuildContext context, {
  required String title,
  required String message,
  bool canSave = true,
  String keyPrefix = 'unsaved',
}) => showAppDialog<UnsavedChoice>(
  context,
  pageBound: false,
  // It answers the navigation that raised it (the browser «Назад» over a form
  // with changes): the browser's «назад» belongs to that navigation and is not
  // a separate layer.
  backLayer: false,
  builder: (dialogContext) => CallbackShortcuts(
    bindings: {
      if (canSave)
        const PrimaryActivator(LogicalKeyboardKey.keyS): () =>
            Navigator.of(dialogContext).pop(UnsavedChoice.save),
    },
    child: AppDialog(
      key: Key('$keyPrefix-dialog'),
      semanticsId: 'unsaved',
      // A question: a window in the middle on a phone too.
      alert: true,
      title: title,
      dismissLabel: 'Продовжити редагування',
      dismissKey: Key('$keyPrefix-stay'),
      // The refusal keeps the focus only when there is nothing to save.
      dismissAutofocus: !canSave,
      actions: [
        _PopButton(
          key: Key('$keyPrefix-discard'),
          result: UnsavedChoice.discard,
          label: 'Закрити без запису',
        ),
      ],
      primary: canSave
          ? DialogPrimary.button(
              key: Key('$keyPrefix-save'),
              autofocus: true,
              onPressed: () =>
                  Navigator.of(dialogContext).pop(UnsavedChoice.save),
              label: const Text('Записати і закрити'),
            )
          : null,
      child: Text(message),
    ),
  ),
);

class _PopButton extends StatelessWidget {
  const _PopButton({Key? key, required this.result, required this.label})
    : _key = key;

  final Key? _key;
  final Object result;
  final String label;

  @override
  Widget build(BuildContext context) => withSemanticsId(
    actionIdOf(_key),
    OutlinedButton(
      key: _key,
      onPressed: () => Navigator.of(context).pop(result),
      child: Text(label),
    ),
  );
}
