import 'package:material_ui/material_ui.dart';

import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';

/// Answer of [askSaveBeforePrint].
enum PrintSaveChoice {
  /// Save the changes, then print the saved document.
  save,

  /// Print the version stored on the server, keep the changes unsaved.
  printSaved,
}

/// The server prints the saved document, so this asks to save a new or changed
/// one first. Returns `null` if printing is cancelled.
Future<PrintSaveChoice?> askSaveBeforePrint(
  BuildContext context, {
  required bool isNew,
  bool posted = false,
}) => showAppDialog<PrintSaveChoice>(
  context,
  builder: (context) => AppDialog(
    key: const Key('confirm-save-before-print'),
    title: isNew
        ? 'Записати документ перед друком?'
        : 'Записати зміни перед друком?',
    dismissKey: const Key('print-cancel'),
    actions: [
      if (!isNew)
        TextButton(
          key: const Key('print-saved-version'),
          onPressed: () =>
              Navigator.of(context).pop(PrintSaveChoice.printSaved),
          child: const Text('Друкувати записану версію'),
        ),
    ],
    primary: DialogPrimary.button(
      key: const Key('print-save-and-print'),
      autofocus: true,
      onPressed: () => Navigator.of(context).pop(PrintSaveChoice.save),
      label: const Text('Записати і друкувати'),
    ),
    child: Text(
      isNew
          ? 'Друкувати можна лише записаний документ. Після запису йому буде '
                'присвоєно номер.'
          : 'Друкована форма будується за записаною версією документа: '
                'незаписаних змін на ній не буде.'
                '${posted ? ' Під час запису проведений документ буде перепроведено.' : ''}',
    ),
  ),
);
