import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../shell/routes.dart';
import '../help/help_link.dart';
import 'users_page/users_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// The part «Ролі й права» of the help (the anchor of its heading):
/// F1 on the tab «Ролі» and in the form of a role.
const usersRolesHelp = PageHelpTopic('users', anchor: 'ролі-й-права');

/// The routes of the roles: the «Ролі» tab of «Користувачі». The role form is a
/// page of the Enterprise role editor (`users_slots.dart`).
abstract final class UsersRoutes {
  /// `/admin/users?tab=roles`.
  static const roles = '${AppRoutes.adminUsers}?tab=roles';
}

/// `/admin/users?tab=users|sessions|tokens|roles[&connect=1]`.
final usersRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.adminUsers,
    pageBuilder: (context, state) {
      final tab = UsersTab.parse(state.uri.queryParameters['tab']);
      return MenuPage(
        key: state.pageKey,
        child: UsersPage(
          key: ValueKey(tab),
          initialTab: tab,
          connect: state.uri.queryParameters['connect'] == '1',
        ),
      );
    },
  ),
];
