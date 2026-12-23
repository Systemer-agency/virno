// Drives the user dialog (`UserDialog`): «Новий користувач» / «Користувач «…»»,
// «Ім'я», «Посада», the new user's password with its repeat and «Попросити
// змінити пароль під час першого входу», «Ролі», «Записати (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/users/users_page/user_dialog/user_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../check_list/check_list_harness.dart';

class UserDialogHarness extends AppDialogHarness {
  UserDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UserDialogHarness>(
    'діалог користувача',
    _isDialog,
    UserDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is UserDialog;

  FieldHarness get nameField => field('name');
  FieldHarness get positionField => field('position');

  /// «Пароль» and «Повтор пароля» of a new user.
  FieldHarness get passwordField => field('password');
  FieldHarness get repeatField => field('repeat');

  /// «Попросити змінити пароль під час першого входу» of a new user.
  FieldHarness get mustChangeField => field('mustChangePassword');

  /// Types [password] into «Пароль» and «Повтор пароля».
  Future<void> enterPassword(String password) async {
    await passwordField.enterText(password);
    await repeatField.enterText(password);
  }

  /// «Ролі»: a checkbox for each role of the database.
  CheckListHarness get roles => first(CheckListHarness.kind);

  /// Why the roles could not be read (1007 of `access.role.list`).
  ErrorPanelHarness get rolesError =>
      byKey(ErrorPanelHarness.kind, const Key('user-roles-error'));

  ButtonHarness get saveButton => button(const Key('user-save'));
}
