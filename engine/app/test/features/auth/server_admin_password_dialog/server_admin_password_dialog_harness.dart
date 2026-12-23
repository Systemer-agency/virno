// Harness of «Змінити / Задати пароль адміністратора програми»
// (`ServerAdminPasswordDialog`) of the card «Сервер обліку».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// `ServerAdminPasswordDialog` (a `FormDialog`, key
/// `server-admin-password-dialog`): the current password (a change only),
/// the new one, its repeat and «Зберегти».
class ServerAdminPasswordDialogHarness extends AppDialogHarness {
  ServerAdminPasswordDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ServerAdminPasswordDialogHarness>(
    'пароль адміністратора програми (зміна)',
    _isDialog,
    ServerAdminPasswordDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The dialog on the screen (by its key).
  static ServerAdminPasswordDialogHarness on(Harness screen) => screen.byKey(
    ServerAdminPasswordDialogHarness.kind,
    const Key('server-admin-password-dialog'),
  );

  FieldHarness get currentField => field('serverPassword');
  FieldHarness get newField => field('password');
  FieldHarness get repeatField => field('repeat');
  ButtonHarness get saveButton =>
      button(const Key('server-admin-password-save'));

  /// Types the new password twice and clicks «Зберегти».
  Future<void> setPassword(String password) async {
    await newField.enterText(password);
    await repeatField.enterText(password);
    await saveButton.tap();
  }

  /// [setPassword] with the current one first.
  Future<void> change(String current, String password) async {
    await currentField.enterText(current);
    await setPassword(password);
  }
}
