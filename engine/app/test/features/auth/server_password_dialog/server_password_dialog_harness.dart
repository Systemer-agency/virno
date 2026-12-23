// Harness of «Пароль адміністратора програми» (`ServerPasswordDialog`), which
// asks for the password at the moment of a server action.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// `ServerPasswordDialog` (a `FormDialog`, key `server-password-dialog`):
/// the field of the password and «Продовжити».
class ServerPasswordDialogHarness extends AppDialogHarness {
  ServerPasswordDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ServerPasswordDialogHarness>(
    'пароль адміністратора програми',
    _isDialog,
    ServerPasswordDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The dialog on the screen (by its key).
  static ServerPasswordDialogHarness on(Harness screen) => screen.byKey(
    ServerPasswordDialogHarness.kind,
    const Key('server-password-dialog'),
  );

  FieldHarness get passwordField => field('serverPassword');
  ButtonHarness get continueButton => button(const Key('server-password-save'));

  /// Types [password] and presses Enter (which confirms from the only field).
  Future<void> enter(String password) async {
    await passwordField.enterText(password);
    await keys.enterAsTheBrowser();
  }
}
