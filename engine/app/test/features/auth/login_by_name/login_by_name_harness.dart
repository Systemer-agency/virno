// Harness of the login by names (`LoginByName`): the names of the database and
// of the user, the password (or the user's own in place of the one the
// administrator gave), «Увійти» and «Керування базами…».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/auth/login_by_name/login_by_name.dart';

import '../../../harness_core/harness.dart';

class LoginByNameHarness extends Harness {
  LoginByNameHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<LoginByNameHarness>(
    'вхід за назвою бази',
    _isForm,
    LoginByNameHarness.new,
  );

  static bool _isForm(Widget w) => w is LoginByName;

  /// «База», «Ваше ім'я», «Пароль».
  FieldHarness get base => field('base');
  FieldHarness get user => field('user');
  FieldHarness get password => field('password');

  /// «Повтор пароля» of the user's own password.
  FieldHarness get repeat => field('repeat');

  /// «Нещодавні бази»: shown once this client knows two or more.
  WidgetHarness get recentButton =>
      byKey(WidgetHarness.kind, const Key('login-recent'));

  /// Picks the database [baseId] under «Нещодавні бази».
  Future<void> chooseRecent(String baseId) async {
    await recentButton.tap();
    await MenuHarness(tester).choose(Key('login-recent-$baseId'));
  }

  /// «Увійти (Enter)».
  ButtonHarness get submitButton => button(const Key('action-login'));

  /// The message above the form (a session ended).
  NoticeBannerHarness get message =>
      byKey(NoticeBannerHarness.kind, const Key('login-message'));

  /// «Адміністратор бази просить задати свій пароль…».
  NoticeBannerHarness get changePasswordNotice =>
      byKey(NoticeBannerHarness.kind, const Key('login-change-password'));

  /// «Керування базами…» under the form.
  ButtonHarness get basesButton =>
      byKey(ButtonHarness.kind, const Key('login-bases'));

  /// Types the three and presses «Увійти».
  Future<void> logIn(String base, String user, String password) async {
    await this.base.enterText(base);
    await this.user.enterText(user);
    await this.password.enterText(password);
    await submitButton.tap();
  }
}
