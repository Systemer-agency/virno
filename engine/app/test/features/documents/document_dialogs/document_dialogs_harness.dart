// Drives the question of `document_dialogs.dart`: «Записати … перед друком?».
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

/// The document questions on the screen.
extension DocumentDialogs on ScreenHarness {
  /// «Записати документ / зміни перед друком?» (`askSaveBeforePrint`;
  /// its buttons: `SaveBeforePrintDialogHarness` of the print harness).
  AppDialogHarness get savePrintQuestion =>
      byKey(AppDialogHarness.kind, const Key('confirm-save-before-print'));
}
