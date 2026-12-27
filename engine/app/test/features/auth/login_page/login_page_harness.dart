// Harness of the login page (`LoginPage`): the database, the users, the
// password (a new one and its repeat, the notices for a user without a password
// and for changing an assigned one), «Увійти», the first user of a new
// database, «Керування базами…», the card's «Повідомити про проблему» or the
// line that replaces it before the login on a network server, «Вхід як», the
// hint on where the password comes from; the user chip of the top bar
// («Вийти»).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/auth/first_user_form.dart';
import 'package:oblik/features/auth/login_page/login_page.dart';
import 'package:oblik/features/auth/user_chip.dart';

import '../../../harness_core/harness.dart';

class LoginHarness extends Harness {
  LoginHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<LoginHarness>(
    'вхід',
    _isLogin,
    LoginHarness.new,
  );

  static bool _isLogin(Widget w) => w is LoginPage;

  /// The database: a list when there are several, a read-only field otherwise.
  DsDropdownHarness get baseList =>
      byKey(DsDropdownHarness.kind, const Key('login-base'));
  DsReadOnlyFieldHarness get baseField =>
      byKey(DsReadOnlyFieldHarness.kind, const Key('login-base'));

  /// The user [id] in the list of users.
  WidgetHarness user(String id) =>
      byKey(WidgetHarness.kind, Key('login-user-$id'));

  /// The id of the user the list offers (whose row is selected), or `null` if
  /// there is none.
  String? get offeredUser {
    for (final e in [element, ...descendantsOf(element)]) {
      final w = e.widget;
      if (w is! ListTile || !w.selected) continue;
      if (w.key case ValueKey<String>(:final value)
          when value.startsWith('login-user-')) {
        return value.substring('login-user-'.length);
      }
    }
    return null;
  }

  /// «Хто ви?»: the users of the database, the password of the chosen one and
  /// «Увійти».
  WidgetHarness get users =>
      byKey(WidgetHarness.kind, const Key('login-users'));

  /// «Пароль» for a user who has a password (not the one in the first user form
  /// above the list of a demo database).
  FieldHarness get password => users.field('password');

  /// «Повтор пароля» for a user without a password.
  FieldHarness get repeat => users.field('repeat');

  /// «У вас ще немає пароля. Задайте пароль, щоб увійти…».
  NoticeBannerHarness get setPasswordNotice =>
      byKey(NoticeBannerHarness.kind, const Key('login-set-password'));

  /// «…Пароль цій людині задає адміністратор бази…», shown for a user without a
  /// password on a network server instead of the fields.
  NoticeBannerHarness get adminSetsPasswordNotice =>
      byKey(NoticeBannerHarness.kind, const Key('login-admin-sets-password'));

  /// «Адміністратор бази просить задати свій пароль…» after the password
  /// the administrator gave.
  NoticeBannerHarness get changePasswordNotice =>
      byKey(NoticeBannerHarness.kind, const Key('login-change-password'));

  /// «Увійти (Enter)».
  ButtonHarness get submitButton => button(const Key('action-login'));

  ButtonHarness get newBaseButton =>
      byKey(ButtonHarness.kind, const Key('login-new-base'));

  /// The message above the form (a session ended, a database of another epoch).
  NoticeBannerHarness get message =>
      byKey(NoticeBannerHarness.kind, const Key('login-message'));

  /// The «…У вигаданих людей демо-бази пароль — demo.» hint of a demo database.
  NoticeBannerHarness get demoHint =>
      byKey(NoticeBannerHarness.kind, const Key('login-demo-hint'));

  /// The first user form of a new database.
  WidgetHarness get firstUser =>
      byKey(WidgetHarness.kind, const Key('first-user'));

  /// Chooses the user [id], types [password] and presses «Увійти».
  Future<void> logIn(String id, String password) async {
    await user(id).tap();
    await this.password.enterText(password);
    await submitButton.tap();
  }

  /// The fields of the first user of a new database.
  FirstUserFieldsHarness get firstUserFields =>
      first(FirstUserFieldsHarness.kind);

  /// «Повідомити про проблему» in the title of the card.
  ToolbarIconButtonHarness get bugReportButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('login-bug-report'));

  /// «Повідомити про проблему можна після входу…», shown instead of the button
  /// where the server takes no report before the login.
  WidgetHarness get reportAfterLogin =>
      byKey(WidgetHarness.kind, const Key('login-report-after-login'));

  /// «Код програми» at the foot of the card.
  ButtonHarness get source => button(const Key('login-source'));

  /// «Вхід як: <людина>» over the password.
  WidgetHarness get loginAs => byKey(WidgetHarness.kind, const Key('login-as'));

  /// «Пароль дає адміністратор бази…» under the password on a network
  /// server.
  WidgetHarness get passwordHint =>
      byKey(WidgetHarness.kind, const Key('login-password-hint'));

  /// «Нова база» for a database that cannot be opened.
  Future<void> newBase() => newBaseButton.tap();

  /// «Керування базами…» under the form: the list of the server's databases on
  /// the same screen (its harness is that of `BasesManager`).
  ButtonHarness get basesButton =>
      byKey(ButtonHarness.kind, const Key('login-bases'));

  /// «Керування базами…».
  Future<void> openBases() => basesButton.tap();
}

/// `FirstUserFields`: name, position, password and its repeat.
class FirstUserFieldsHarness extends Harness {
  FirstUserFieldsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FirstUserFieldsHarness>(
    'перший користувач',
    _isForm,
    FirstUserFieldsHarness.new,
  );

  static bool _isForm(Widget w) => w is FirstUserFields;

  FieldHarness get name => field('name');
  FieldHarness get password => field('password');
  FieldHarness get repeat => field('repeat');

  /// «Створити й увійти (Ctrl+Enter)».
  ButtonHarness get submitButton => button(const Key('action-submit'));

  Future<void> submit() => submitButton.tap();
}

/// `UserChip`: the signed-in user in the top bar and its menu.
class UserChipHarness extends Harness {
  UserChipHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UserChipHarness>(
    'користувач',
    _isChip,
    UserChipHarness.new,
  );

  static bool _isChip(Widget w) => w is UserChip;

  /// The `PopupMenuButton` (key `user-chip`); it shows nothing without a
  /// session.
  WidgetHarness get chip => byKey(WidgetHarness.kind, const Key('user-chip'));

  /// Opens the menu of the user.
  Future<MenuHarness> openMenu() async {
    await chip.tap();
    return MenuHarness(tester);
  }

  /// «Вийти».
  Future<void> logOut() async {
    final menu = await openMenu();
    await menu.choose(const Key('user-chip-logout'));
  }
}

extension LoginLookup on Harness {
  /// The user chip of the top bar (its button, `user-chip`).
  UserChipHarness get userChip => first(UserChipHarness.kind);
}
