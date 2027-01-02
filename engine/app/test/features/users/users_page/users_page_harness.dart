// Drives «Користувачі» (`UsersView`), «Ролі» (`RolesView`), «Хто працює»
// (`SessionsView`), «Токени агентів» (`AgentTokensView`), the user, password,
// agent token and «Підключити ШІ-агента» dialogs, «Мережевий доступ»
// (`NetworkSettingsView`) and the presence banners of a form.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/network_settings_view.dart';
import 'package:oblik/features/users/users_page/agent_tokens_view.dart';
import 'package:oblik/features/users/users_page/sessions_view.dart';
import 'package:oblik/features/users/users_page/users_page.dart';

import '../../../harness_core/harness.dart';
import 'agent_connect_dialog/agent_connect_dialog_harness.dart';
import 'agent_token_dialog/agent_token_dialog_harness.dart';
import 'roles_view/roles_view_harness.dart';
import 'user_dialog/user_dialog_harness.dart';
import 'user_rights_dialog/user_rights_dialog_harness.dart';

export 'agent_connect_dialog/agent_connect_dialog_harness.dart';
export 'agent_token_dialog/agent_token_dialog_harness.dart';
export 'roles_view/roles_view_harness.dart';
export 'user_dialog/user_dialog_harness.dart';
export 'user_rights_dialog/user_rights_dialog_harness.dart';

/// Drives the list of users and its commands.
class UsersViewHarness extends Harness {
  UsersViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UsersViewHarness>(
    'користувачі',
    _isView,
    UsersViewHarness.new,
  );

  static bool _isView(Widget w) => w is UsersView;

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  DenseTableHarness get table => list.table;

  ButtonHarness get createButton => list.action('create');
  ButtonHarness get passwordButton => list.action('setPassword');

  /// «Права користувача…».
  ButtonHarness get rightsButton => list.action('rights');

  /// «Права користувача «…»» (in the overlay).
  UserRightsDialogHarness get rightsDialog =>
      screen.first(UserRightsDialogHarness.kind);

  /// «Підключити ШІ-агента…».
  ButtonHarness get connectButton => list.action('connectAgent');

  /// «Підключити ШІ-агента» (in the overlay).
  AgentConnectDialogHarness get connectDialog =>
      screen.first(AgentConnectDialogHarness.kind);

  /// «Показати вимкнених».
  DsCheckboxHarness get showDisabled =>
      byKey(DsCheckboxHarness.kind, const Key('users-show-disabled'));

  /// A click on the row of the user [name].
  Future<void> selectUser(String name) => table.rowWithText(name).select();

  /// The user dialog (in the overlay).
  UserDialogHarness get userDialog => screen.first(UserDialogHarness.kind);

  /// «Задати пароль…» (in the overlay).
  PasswordDialogHarness get passwordDialog =>
      screen.byKey(PasswordDialogHarness.kind, const Key('password-dialog'));

  /// «Вимкнути?» → «Вимкнути».
  ButtonHarness get disableConfirmButton => screen.confirmDialog.confirmButton;
}

/// «Адміністрування → Користувачі» (`UsersPage`): the title and the tabs
/// «Користувачі» and «Хто працює».
class UsersPageHarness extends Harness {
  UsersPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UsersPageHarness>(
    'сторінка користувачів',
    _isPage,
    UsersPageHarness.new,
  );

  static bool _isPage(Widget w) => w is UsersPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// The tabs of the page.
  AppTabBarHarness get tabs => first(AppTabBarHarness.kind);

  /// The tab «Користувачі», once shown.
  UsersViewHarness get users => first(UsersViewHarness.kind);

  /// The tab «Ролі», once shown.
  RolesViewHarness get roles => first(RolesViewHarness.kind);

  /// The tab «Хто працює», once shown.
  SessionsViewHarness get sessions => first(SessionsViewHarness.kind);

  /// The tab «Токени агентів», once shown.
  AgentTokensViewHarness get tokens => first(AgentTokensViewHarness.kind);
}

/// «Токени агентів».
class AgentTokensViewHarness extends Harness {
  AgentTokensViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AgentTokensViewHarness>(
    'токени агентів',
    _isView,
    AgentTokensViewHarness.new,
  );

  static bool _isView(Widget w) => w is AgentTokensView;

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  DenseTableHarness get table => list.table;

  /// «Видати токен (Ins)».
  ButtonHarness get createButton => list.action('create');

  /// «Відкликати (Del)».

  /// «Підключити ШІ-агента…».
  ButtonHarness get connectButton => list.action('connectAgent');

  /// «Підключити ШІ-агента» (in the overlay).
  AgentConnectDialogHarness get connectDialog =>
      screen.first(AgentConnectDialogHarness.kind);

  /// «Показати відкликані».
  DsCheckboxHarness get showRevoked =>
      byKey(DsCheckboxHarness.kind, const Key('agent-tokens-show-revoked'));

  /// «Видати токен агента» (in the overlay).
  AgentTokenDialogHarness get dialog =>
      screen.first(AgentTokenDialogHarness.kind);

  /// «Відкликати?» → «Відкликати».
  ButtonHarness get revokeConfirmButton => screen.confirmDialog.confirmButton;
}

/// «Хто працює».
class SessionsViewHarness extends Harness {
  SessionsViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SessionsViewHarness>(
    'хто працює',
    _isView,
    SessionsViewHarness.new,
  );

  static bool _isView(Widget w) => w is SessionsView;

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  DenseTableHarness get table => list.table;

  /// «Завершити сеанс (Del)».
  /// «Завершити сеанс» is red, so it is in «⋮».
  Future<({bool enabled, String? reason})> get endCommand =>
      list.command('endSession');

  /// «Завершити сеанс?» → «Завершити сеанс».
  ButtonHarness get endConfirmButton => screen.confirmDialog.confirmButton;
}

/// «Мережевий доступ».
class NetworkSettingsViewHarness extends Harness {
  NetworkSettingsViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NetworkSettingsViewHarness>(
    'мережевий доступ',
    _isView,
    NetworkSettingsViewHarness.new,
  );

  static bool _isView(Widget w) => w is NetworkSettingsView;

  /// «Дозволити підключення з інших комп'ютерів…».
  DsCheckboxHarness get enabled =>
      byKey(DsCheckboxHarness.kind, const Key('network-enabled'));

  WidgetHarness part(String key) => byKey(WidgetHarness.kind, Key(key));
  ButtonHarness get saveButton => button(const Key('action-save'));

  /// «Задано змінними оточення …»: the settings the server took from its
  /// environment.
  NoticeBannerHarness get environment =>
      byKey(NoticeBannerHarness.kind, const Key('network-env'));

  /// The warning before the switch-on (in the overlay).
  ConfirmDialogHarness get warning =>
      screen.byKey(ConfirmDialogHarness.kind, const Key('network-warning'));
}

/// What a page shows about the other users: the presence banners of a
/// form.
class PresenceHarness extends Harness {
  PresenceHarness(WidgetTester tester)
    : super(tester, ScreenHarness(tester).root, 'присутність');

  /// «Також відкрито: …».
  NoticeBannerHarness get others =>
      byKey(NoticeBannerHarness.kind, const Key('presence-others'));

  /// «… теж редагує …» with «Зрозуміло».
  NoticeBannerHarness get conflict =>
      byKey(NoticeBannerHarness.kind, const Key('presence-conflict'));

  ButtonHarness get conflictOkButton =>
      button(const Key('presence-conflict-ok'));
}
