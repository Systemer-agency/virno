// Harness of «Змінити пароль» / «Задати пароль» (`PasswordDialog`) of the
// user chip and of «Користувачі».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// `PasswordDialog` (a `FormDialog`, key `password-dialog`): the fields
/// of the current, the new and the repeated password, «Попросити змінити
/// пароль під час першого входу» of another user, «Зберегти».
class PasswordDialogHarness extends AppDialogHarness {
  PasswordDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PasswordDialogHarness>(
    'діалог пароля',
    _isDialog,
    PasswordDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  FieldHarness get currentField => field('currentPassword');
  FieldHarness get newField => field('password');
  FieldHarness get repeatField => field('repeat');

  /// «Попросити змінити пароль під час першого входу» (another user only).
  FieldHarness get mustChangeField => field('mustChangePassword');
  ButtonHarness get saveButton => button(const Key('password-save'));

  /// There is no «Прибрати пароль» (a password is never removed); the getter is
  /// kept so that the tests can say so.
  ButtonHarness get clearButton => button(const Key('password-clear'));

  /// Types the new password twice and clicks «Зберегти».
  Future<void> setPassword(String password) async {
    await newField.enterText(password);
    await repeatField.enterText(password);
    await saveButton.tap();
  }
}
