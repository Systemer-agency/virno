// The screen run over the dialogs a bookkeeper opens from the screens of the
// run with the standard keys: a new document of a chosen type (Ins in the
// journal of all documents), the mark for deletion (Del), the question about
// unsaved changes (Esc after typing), the choice from a catalog (F4), the
// command palette (Ctrl+K). A dialog that does not open is a note in the report
// (screen_run.dart). The problem report (Ctrl+Shift+B) is not in the run: it
// takes a picture of the window, which does not finish within a test's time.
import 'package:flutter/services.dart';

import '../../harness_core/harness.dart';
import '../../support/screen_fixtures.dart';
import 'screen_run.dart';

/// The form of the sample sales invoice.
String get _invoice =>
    '/documents/${sampleDocumentId(_index('trade.sales_invoice'))}';

int _index(String code) =>
    dumpedDocumentTypes.indexWhere((t) => (t! as Map)['code'] == code);

void main() {
  runScreens([
    ScreenCase(
      'dialog:create-type',
      '/documents',
      open: (app) async {
        await app.journal.table.focus();
        await app.screen.keys.press(LogicalKeyboardKey.insert);
      },
    ),
    ScreenCase(
      'dialog:mark-deletion',
      '/documents?type=trade.sales_invoice',
      open: (app) async {
        await app.journal.table.focus();
        await app.screen.keys.press(LogicalKeyboardKey.delete);
      },
    ),
    ScreenCase(
      'dialog:unsaved',
      _invoice,
      open: (app) async {
        await app.documentForm.field('comment').enterText('Зміна');
        await app.screen.keys.escape();
      },
    ),
    ScreenCase(
      'dialog:pick-counterparty',
      _invoice,
      open: (app) => app.documentForm.field('counterparty').openPicker(),
    ),
    ScreenCase(
      'dialog:command-palette',
      '/',
      open: (app) => app.screen.keys.ctrl(LogicalKeyboardKey.keyK),
    ),
  ], screenRpc);
}
